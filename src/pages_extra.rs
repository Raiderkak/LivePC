//! Dashboard and Startup pages.

use std::collections::VecDeque;

use eframe::egui::{self, Color32, RichText};

use crate::app::{App, Cmd, Tab};
use crate::boot;
use crate::help;
use crate::monitor::{Dash, Temp};
use crate::sensors::Proc;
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

fn desc(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(WEAK));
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

/// One component column: coloured title, big value, sub-title (hardware name) and a list of rows.
struct InfoCard {
    title: String,
    subtitle: String,
    color: Color32,
    big: Option<(String, Color32)>,
    rows: Vec<(String, String, Color32)>,
}

fn split_name(name: &str) -> (String, String) {
    match name.split_once(" · ") {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (name.to_string(), String::new()),
    }
}

fn deg(v: f32) -> String {
    format!("{:.0} °C", v)
}

fn info_card(ui: &mut egui::Ui, c: &InfoCard) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            chip(ui, &c.title, c.color);
        });
        match &c.big {
            Some((txt, col)) => {
                ui.label(RichText::new(txt).size(32.0).strong().color(*col));
            }
            None => {
                ui.label(RichText::new("—").size(32.0).strong().color(WEAK));
            }
        }
        if !c.subtitle.is_empty() {
            ui.label(RichText::new(&c.subtitle).size(12.5).color(WEAK));
        }
        ui.add_space(4.0);
        for (k, v, col) in &c.rows {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(shorten(k, 28)).size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(v).size(13.5).strong().color(*col));
                });
            });
        }
    });
}

/// Lays the cards out in columns (3 per row on wide windows, 2 on narrow ones), growing downwards.
fn info_columns(ui: &mut egui::Ui, cards: Vec<InfoCard>) {
    if cards.is_empty() {
        return;
    }
    let per_row = if ui.available_width() < 760.0 { 2 } else { 3 };
    for chunk in cards.chunks(per_row) {
        ui.columns(per_row, |cols| {
            for (i, c) in chunk.iter().enumerate() {
                info_card(&mut cols[i], c);
            }
        });
        ui.add_space(6.0);
    }
}

fn build_cards(d: &Dash, temps: &[Temp], ram_pct: f32) -> Vec<InfoCard> {
    let mut cards: Vec<InfoCard> = Vec::new();
    let has = |kind: &str| temps.iter().any(|t| t.kind == kind);
    let max_of = |kind: &str| temps.iter().filter(|t| t.kind == kind).map(|t| t.value).fold(f32::MIN, f32::max);
    let big_for = |kind: &str| -> Option<(String, Color32)> {
        if has(kind) {
            let m = max_of(kind);
            Some((deg(m), temp_color(m)))
        } else {
            None
        }
    };

    // ---- processor
    let mut rows: Vec<(String, String, Color32)> = Vec::new();
    let mut sub = d.cpu_name.clone();
    for t in temps.iter().filter(|t| t.kind == "CPU") {
        let (s, hw) = split_name(&t.name);
        if !hw.is_empty() {
            sub = hw;
        }
        rows.push((s, deg(t.value), temp_color(t.value)));
    }
    if !has("CPU") {
        rows.push(("Температура".into(), "нет данных".into(), WEAK));
    }
    if d.fast_seen {
        rows.push(("Загрузка".into(), format!("{:.0}%", d.cpu), load_color(d.cpu)));
    }
    if let Some(w) = d.helper.as_ref().and_then(|h| h.cpu_power()) {
        rows.push(("Потребление".into(), format!("{:.0} Вт", w), TEXT));
    }
    cards.push(InfoCard { title: "ПРОЦЕССОР".into(), subtitle: sub, color: kind_color("CPU"), big: big_for("CPU"), rows });

    // ---- graphics card
    let mut rows: Vec<(String, String, Color32)> = Vec::new();
    let mut sub = d.gpu_display_name();
    for t in temps.iter().filter(|t| t.kind == "GPU") {
        let (s, hw) = split_name(&t.name);
        if !hw.is_empty() {
            sub = hw;
        }
        rows.push((s, deg(t.value), temp_color(t.value)));
    }
    if !has("GPU") {
        rows.push(("Температура".into(), "нет данных".into(), WEAK));
    }
    if let Some(l) = d.gpu_load() {
        rows.push(("Загрузка".into(), format!("{:.0}%", l), load_color(l)));
    }
    let vram = d.vram_text();
    if !vram.is_empty() {
        rows.push(("Видеопамять".into(), vram.replace(" видеопамяти", ""), TEXT));
    }
    if let Some(w) = d.helper.as_ref().and_then(|h| h.gpu_power()) {
        rows.push(("Потребление".into(), format!("{:.0} Вт", w), TEXT));
    }
    cards.push(InfoCard { title: "ВИДЕОКАРТА".into(), subtitle: sub, color: kind_color("GPU"), big: big_for("GPU"), rows });

    // ---- memory
    let mut rows: Vec<(String, String, Color32)> = Vec::new();
    for t in temps.iter().filter(|t| t.kind == "RAM") {
        let (s, _) = split_name(&t.name);
        rows.push((s, deg(t.value), temp_color(t.value)));
    }
    rows.push(("Занято".into(), format!("{:.1} / {:.1} ГБ", gb(d.ram_used), gb(d.ram_total)), TEXT));
    rows.push(("Свободно".into(), format!("{:.1} ГБ", gb(d.ram_total.saturating_sub(d.ram_used))), TEXT));
    cards.push(InfoCard {
        title: "ОПЕРАТИВНАЯ ПАМЯТЬ".into(),
        subtitle: String::new(),
        color: kind_color("RAM"),
        big: if has("RAM") { big_for("RAM") } else { Some((format!("{:.0}%", ram_pct), load_color(ram_pct))) },
        rows,
    });

    // ---- motherboard / thermal zones
    if has("Board") {
        let rows = temps
            .iter()
            .filter(|t| t.kind == "Board")
            .map(|t| (split_name(&t.name).0, deg(t.value), temp_color(t.value)))
            .collect();
        cards.push(InfoCard {
            title: "ПЛАТА И ЗОНЫ".into(),
            subtitle: String::new(),
            color: kind_color("Board"),
            big: big_for("Board"),
            rows,
        });
    }

    // ---- drives
    if has("Disk") {
        let disks: Vec<&Temp> = temps.iter().filter(|t| t.kind == "Disk").collect();
        let rows = disks
            .iter()
            .map(|t| {
                let (s, hw) = split_name(&t.name);
                (if hw.is_empty() { s } else { hw }, deg(t.value), temp_color(t.value))
            })
            .collect();
        cards.push(InfoCard {
            title: "НАКОПИТЕЛИ".into(),
            subtitle: format!("накопителей: {}", disks.len()),
            color: kind_color("Disk"),
            big: big_for("Disk"),
            rows,
        });
    }
    cards
}

enum Metric {
    Cpu,
    Ram,
    Gpu,
}

/// Task-Manager-like "top consumers" list with bars.
fn proc_list(ui: &mut egui::Ui, title: &str, color: Color32, items: Vec<&Proc>, metric: Metric) {
    card(ui, |ui| {
        ui.label(RichText::new(title).size(12.5).strong().color(WEAK));
        if items.is_empty() {
            ui.label(RichText::new("нет активных процессов").size(12.5).color(WEAK));
            return;
        }
        let max_ram = items.iter().map(|p| p.ram_mb).fold(1.0_f32, f32::max);
        for p in items {
            let (value, frac) = match metric {
                Metric::Cpu => (format!("{:.1}%", p.cpu), p.cpu / 100.0),
                Metric::Gpu => (format!("{:.1}%", p.gpu), p.gpu / 100.0),
                Metric::Ram => {
                    if p.ram_mb >= 1024.0 {
                        (format!("{:.1} ГБ", p.ram_mb / 1024.0), p.ram_mb / max_ram)
                    } else {
                        (format!("{:.0} МБ", p.ram_mb), p.ram_mb / max_ram)
                    }
                }
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(shorten(&p.name, 20)).size(13.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(value).size(13.5).strong());
                });
            });
            ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).desired_height(6.0).fill(color));
            ui.add_space(2.0);
        }
    });
}

fn boot_color(s: f32) -> Color32 {
    if s < 30.0 {
        GREEN
    } else if s < 60.0 {
        ORANGE
    } else {
        RED
    }
}

fn boot_verdict(s: f32) -> &'static str {
    if s < 30.0 {
        "быстрая загрузка"
    } else if s < 60.0 {
        "обычная загрузка"
    } else {
        "медленная загрузка"
    }
}

impl App {
    // ================================================================ dashboard
    pub fn page_dashboard(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Обзор системы",
            &format!("Компьютер работает без перезагрузки: {}", fmt_uptime(self.dash.uptime)),
        );
        intro_card(ui, "intro_dash", help::INTRO_DASHBOARD);
        let d = &self.dash;

        let cpu_val = if d.fast_seen { Some(d.cpu) } else { None };
        let gpu_val = if d.fast_seen { d.gpu_load() } else { None };
        let ram_pct = if d.ram_total > 0 { d.ram_used as f32 / d.ram_total as f32 * 100.0 } else { 0.0 };
        let ram_val = if d.fast_seen { Some(ram_pct) } else { None };
        let ram_line1 = format!("{:.1} / {:.1} ГБ", gb(d.ram_used), gb(d.ram_total));
        let ram_line2 = format!("свободно {:.1} ГБ", gb(d.ram_total.saturating_sub(d.ram_used)));
        let gpu_name = d.gpu_display_name();
        let mut cpu_line2 = String::new();
        let mut gpu_line2 = d.vram_text();
        if let Some(h) = &d.helper {
            if let Some(w) = h.cpu_power() {
                cpu_line2 = format!("потребление {:.0} Вт", w);
            }
            if let Some(w) = h.gpu_power() {
                if !gpu_line2.is_empty() {
                    gpu_line2.push_str(" · ");
                }
                gpu_line2.push_str(&format!("{:.0} Вт", w));
            }
        }
        if gpu_val.is_none() && d.fast_seen && gpu_line2.is_empty() {
            gpu_line2 = "нет данных о нагрузке".into();
        }

        ui.columns(3, |cols| {
            metric_card(&mut cols[0], "ПРОЦЕССОР", cpu_val, &d.cpu_name, &cpu_line2, &d.cpu_hist, load_color(d.cpu));
            metric_card(&mut cols[1], "ВИДЕОКАРТА", gpu_val, &gpu_name, &gpu_line2, &d.gpu_hist, load_color(gpu_val.unwrap_or(0.0)));
            metric_card(&mut cols[2], "ОПЕРАТИВНАЯ ПАМЯТЬ", ram_val, &ram_line1, &ram_line2, &d.ram_hist, load_color(ram_pct));
        });

        // ---- what loads the system (like Task Manager, but per program name)
        section_title(ui, "Что нагружает систему");
        if let Some(h) = &d.helper {
            ui.columns(3, |cols| {
                proc_list(&mut cols[0], "ПРОЦЕССОР", ACCENT, h.top_cpu(6), Metric::Cpu);
                proc_list(&mut cols[1], "ОПЕРАТИВНАЯ ПАМЯТЬ", CYAN, h.top_ram(6), Metric::Ram);
                proc_list(&mut cols[2], "ВИДЕОКАРТА", PURPLE, h.top_gpu(6), Metric::Gpu);
            });
            let cores = h.cores();
            if !cores.is_empty() {
                section_title(ui, "Ядра процессора");
                card(ui, |ui| {
                    let cols = ((ui.available_width() / 150.0) as usize).clamp(1, 8);
                    egui::Grid::new("cores_grid").num_columns(cols).spacing([16.0, 10.0]).show(ui, |ui| {
                        for (i, (name, v)) in cores.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(format!("{name}  {:.0}%", v)).size(12.5));
                                ui.add(
                                    egui::ProgressBar::new((v / 100.0).clamp(0.0, 1.0))
                                        .desired_width(120.0)
                                        .desired_height(8.0)
                                        .fill(load_color(*v)),
                                );
                            });
                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });
                });
            }
        } else {
            card(ui, |ui| {
                if d.helper_missing {
                    ui.label(RichText::new("Компонент датчиков не найден").strong().color(ORANGE));
                    desc(
                        ui,
                        "Список процессов, температуры и вентиляторы читает вспомогательная программа sensors\\LivePcSensors.exe. \
                         Запускайте livepc.exe из папки, которую вы скачали с GitHub целиком (рядом должна лежать папка sensors).",
                    );
                } else {
                    ui.label(RichText::new("Запускаю датчики...").color(WEAK));
                }
            });
        }

        // ---- components: one column per component (temperatures, load, power ...)
        section_title(ui, "Комплектующие: температуры и состояние");
        let temps = d.temps();
        let sources = d.sources();
        let slow_seen = d.slow_seen || d.helper.is_some();
        let helper_on = d.helper.is_some();
        let pawnio = d.pawnio;
        let has_cpu_temp = temps.iter().any(|t| t.kind == "CPU");
        if !d.fast_seen && temps.is_empty() {
            card(ui, |ui| {
                ui.label(RichText::new("Опрашиваю датчики...").color(WEAK));
            });
        } else {
            info_columns(ui, build_cards(d, &temps, ram_pct));
        }

        if (slow_seen && !has_cpu_temp) || !sources.is_empty() {
            card(ui, |ui| {
                if slow_seen && !has_cpu_temp {
                    if helper_on && !pawnio {
                        ui.label(RichText::new("Нужен драйвер датчиков для процессора").strong().color(ORANGE));
                        desc(
                            ui,
                            "Windows сама не отдаёт температуру процессора и платы: для этого нужен драйвер. Мы используем PawnIO - \
                             подписанный open-source драйвер, который применяют популярные утилиты мониторинга. Устанавливается \
                             одной кнопкой по вашему согласию, после этого перезапустите LIVEPC.",
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled_ui(!self.busy, |ui| {
                                if primary_button(ui, "Установить драйвер PawnIO").clicked() {
                                    *cmd = Some(Cmd::InstallPawnio);
                                }
                            });
                            ui.hyperlink_to("Подробнее: pawnio.eu", "https://pawnio.eu");
                        });
                    } else if helper_on && pawnio {
                        desc(
                            ui,
                            "Драйвер PawnIO установлен, но температура процессора не пришла. Перезапустите LIVEPC. Если не помогло, \
                             ваш процессор или материнская плата могут не поддерживаться.",
                        );
                    } else {
                        desc(
                            ui,
                            "Показаны только температуры, которые Windows отдаёт без драйверов (диски, ACPI-зоны, видеокарты NVIDIA). \
                             Запустите LIVEPC вместе с папкой sensors, чтобы получить остальное.",
                        );
                    }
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
        }

        // ---- fans: one column per fan controller
        if let Some(h) = &d.helper {
            let fans = h.fans();
            if !fans.is_empty() {
                section_title(ui, "Вентиляторы");
                let mut groups: Vec<(String, Vec<(String, f32)>)> = Vec::new();
                for (full, rpm) in &fans {
                    let (name, hw) = split_name(full);
                    match groups.iter_mut().find(|(g, _)| *g == hw) {
                        Some((_, v)) => v.push((name, *rpm)),
                        None => groups.push((hw, vec![(name, *rpm)])),
                    }
                }
                let cards: Vec<InfoCard> = groups
                    .into_iter()
                    .map(|(hw, list)| {
                        let top = list.iter().map(|(_, r)| *r).fold(0.0_f32, f32::max);
                        InfoCard {
                            title: "ВЕНТИЛЯТОРЫ".into(),
                            subtitle: hw,
                            color: GREEN,
                            big: Some((format!("{:.0} об/мин", top), TEXT)),
                            rows: list
                                .into_iter()
                                .map(|(n, r)| {
                                    if r < 1.0 {
                                        (n, "остановлен".to_string(), WEAK)
                                    } else {
                                        (n, format!("{:.0} об/мин", r), TEXT)
                                    }
                                })
                                .collect(),
                        }
                    })
                    .collect();
                info_columns(ui, cards);
            }
        }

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
                if ui.button("Установленные программы").clicked() {
                    *cmd = Some(Cmd::Goto(Tab::Programs));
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
            "Автозагрузка и время запуска",
            "Что запускается вместе с Windows и за сколько секунд компьютер загружается.",
        );
        intro_card(ui, "intro_startup", help::INTRO_STARTUP);

        // ---------------------------------------------------- boot time card
        section_title(ui, "Время запуска Windows");
        let changes = boot::changes();
        card(ui, |ui| {
            if !self.boot_loaded {
                ui.label(RichText::new("Читаю журнал загрузки...").color(WEAK));
                return;
            }
            if let Some(e) = &self.boot_err {
                ui.label(RichText::new("Не удалось прочитать журнал загрузки").strong().color(ORANGE));
                desc(ui, &shorten(e, 200));
            } else if self.boots.is_empty() {
                ui.label(RichText::new("В журнале Windows пока нет записей о времени загрузки").strong().color(ORANGE));
                desc(
                    ui,
                    "Windows записывает время каждой загрузки в журнал диагностики. Если запись выключена или компьютер был \
                     включён недавно, данных нет. Нажмите кнопку и перезагрузите ПК: после этого время появится здесь.",
                );
            }
            ui.add_enabled_ui(!self.busy && (self.boot_err.is_some() || self.boots.is_empty()), |ui| {
                if (self.boot_err.is_some() || self.boots.is_empty()) && ui.button("Включить запись времени загрузки").clicked() {
                    *cmd = Some(Cmd::BootEnableLog);
                }
            });
            if self.boots.is_empty() {
                return;
            }

            let last = &self.boots[0];
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Последняя загрузка").color(WEAK));
                    ui.label(RichText::new(format!("{:.0} сек", last.boot_s)).size(34.0).strong().color(boot_color(last.boot_s)));
                });
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    chip(ui, boot_verdict(last.boot_s), boot_color(last.boot_s));
                    desc(ui, &format!("зафиксирована {}", last.local));
                    if last.main_s > 0.0 {
                        desc(ui, &format!("до рабочего стола: {:.0} сек", last.main_s));
                    }
                });
            });

            // bars: last 10 boots, oldest on the left
            let recent: Vec<&boot::Boot> = self.boots.iter().take(10).collect::<Vec<_>>().into_iter().rev().collect();
            let max = recent.iter().map(|b| b.boot_s).fold(1.0_f32, f32::max);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 96.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(21, 25, 36));
            let n = recent.len().max(1) as f32;
            let slot = (rect.width() - 20.0) / n;
            for (i, b) in recent.iter().enumerate() {
                let h = (rect.height() - 34.0) * (b.boot_s / max).clamp(0.05, 1.0);
                let x = rect.left() + 10.0 + slot * i as f32;
                let bar = egui::Rect::from_min_max(
                    egui::pos2(x + slot * 0.18, rect.bottom() - 18.0 - h),
                    egui::pos2(x + slot * 0.82, rect.bottom() - 18.0),
                );
                ui.painter().rect_filled(bar, 4.0, boot_color(b.boot_s));
                ui.painter().text(
                    egui::pos2(bar.center().x, bar.top() - 2.0),
                    egui::Align2::CENTER_BOTTOM,
                    format!("{:.0}", b.boot_s),
                    egui::FontId::proportional(11.0),
                    TEXT,
                );
                ui.painter().text(
                    egui::pos2(bar.center().x, rect.bottom() - 4.0),
                    egui::Align2::CENTER_BOTTOM,
                    b.local.get(0..5).unwrap_or(""),
                    egui::FontId::proportional(10.0),
                    WEAK,
                );
            }

            // before / after comparison
            ui.add_space(8.0);
            ui.label(RichText::new("Сравнение до и после ваших изменений").strong());
            match changes.first() {
                None => desc(
                    ui,
                    "Отключите ненужные программы в списке ниже, перезагрузите компьютер и вернитесь сюда: LIVEPC сравнит \
                     время загрузки до и после ваших изменений.",
                ),
                Some(first) => {
                    desc(ui, &format!("Вы изменили автозагрузку {} раз, первое изменение: {}.", changes.len(), first.local));
                    match boot::compare(&self.boots, first.unix) {
                        Some(c) => {
                            let diff = c.before_avg - c.after_avg;
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("До: {:.0} сек", c.before_avg)).size(18.0).strong());
                                ui.label(RichText::new("→").size(18.0).color(WEAK));
                                ui.label(RichText::new(format!("После: {:.0} сек", c.after_avg)).size(18.0).strong());
                                if diff >= 1.0 {
                                    chip(ui, &format!("быстрее на {:.0} сек", diff), GREEN);
                                } else if diff <= -1.0 {
                                    chip(ui, &format!("медленнее на {:.0} сек", -diff), RED);
                                } else {
                                    chip(ui, "без заметных изменений", WEAK);
                                }
                            });
                            desc(
                                ui,
                                &format!(
                                    "Среднее по {} загрузкам до и {} после. Время зависит и от других причин (обновления, диск), так что смотрите на несколько загрузок.",
                                    c.n_before, c.n_after
                                ),
                            );
                        }
                        None => desc(
                            ui,
                            "Данных для сравнения пока нет: после изменений нужна хотя бы одна новая загрузка Windows. \
                             Перезагрузите компьютер и откройте эту вкладку снова.",
                        ),
                    }
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if ui.button("Начать сравнение заново").clicked() {
                            *cmd = Some(Cmd::BootReset);
                        }
                    });
                }
            }
        });

        // ---------------------------------------------------- startup list
        section_title(ui, "Программы в автозагрузке");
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
            desc(
                ui,
                "Отключение ничего не удаляет: для реестра и папок Windows получает тот же флаг, что и в Диспетчере задач \
                 (Параметры → Приложения → Автозагрузка), задачи планировщика отключаются, а службы переводятся между \
                 «Автоматически» и «Вручную». Всё включается обратно этим же переключателем. Изменения вступают в силу при \
                 следующем входе в систему.",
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
            desc(ui, help::startup_source(src));
            card(ui, |ui| {
                for (n, &i) in idxs.iter().enumerate() {
                    let e = &self.startup[i];
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(118.0);
                            let mut on = e.enabled;
                            if toggle_ui(ui, &mut on).changed() {
                                *cmd = Some(Cmd::StartupToggle(i, on));
                            }
                            let (txt, col) = if e.source == Source::Service {
                                if e.enabled { ("Служба запускается", GREEN) } else { ("Служба по требованию", WEAK) }
                            } else if e.enabled {
                                ("Запускается", GREEN)
                            } else {
                                ("Не запускается", WEAK)
                            };
                            ui.label(RichText::new(txt).size(11.5).color(col));
                        });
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
