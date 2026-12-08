//! Visual theme and small reusable widgets.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(15, 17, 23);
pub const SIDEBAR: Color32 = Color32::from_rgb(19, 22, 30);
pub const CARD: Color32 = Color32::from_rgb(26, 30, 42);
pub const BORDER: Color32 = Color32::from_rgb(42, 48, 66);
pub const ACCENT: Color32 = Color32::from_rgb(92, 124, 255);
pub const TEXT: Color32 = Color32::from_rgb(232, 235, 242);
pub const WEAK: Color32 = Color32::from_rgb(139, 147, 167);
pub const GREEN: Color32 = Color32::from_rgb(52, 199, 120);
pub const ORANGE: Color32 = Color32::from_rgb(255, 176, 32);
pub const RED: Color32 = Color32::from_rgb(255, 92, 92);

pub fn apply(ctx: &egui::Context) {
    // Native Windows fonts: Segoe UI has Cyrillic and looks like the rest of the system.
    let mut fonts = FontDefinitions::default();
    for (key, file, family) in [
        ("segoe", r"C:\Windows\Fonts\segoeui.ttf", FontFamily::Proportional),
        ("consolas", r"C:\Windows\Fonts\consola.ttf", FontFamily::Monospace),
    ] {
        if let Ok(bytes) = std::fs::read(file) {
            fonts.font_data.insert(key.to_owned(), FontData::from_owned(bytes).into());
            fonts.families.entry(family).or_default().insert(0, key.to_owned());
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 7.0);
    style.spacing.interact_size.y = 26.0;

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(12, 14, 19);
    v.window_rounding = 12.0.into();
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, ACCENT);

    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.rounding = 10.0.into();

    let btn = Color32::from_rgb(36, 41, 58);
    v.widgets.inactive.bg_fill = btn;
    v.widgets.inactive.weak_bg_fill = btn;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.rounding = 8.0.into();

    let hov = Color32::from_rgb(46, 53, 75);
    v.widgets.hovered.bg_fill = hov;
    v.widgets.hovered.weak_bg_fill = hov;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.7));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.hovered.rounding = 8.0.into();

    v.widgets.active.bg_fill = ACCENT.gamma_multiply(0.7);
    v.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.7);
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.rounding = 8.0.into();

    style.visuals = v;
    ctx.set_style(style);
}

// ------------------------------------------------------------ widgets

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(CARD)
        .rounding(12.0)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.16))
        .rounding(6.0)
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(color));
        });
}

pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .rounding(8.0),
    )
}

pub fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(Color32::from_rgb(200, 62, 62))
            .rounding(8.0),
    )
}

pub fn page_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(26.0).strong());
    ui.label(RichText::new(subtitle).color(WEAK));
    ui.add_space(10.0);
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).size(16.0).strong());
}

pub fn nav_item(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let size = Vec2::new(ui.available_width(), 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if selected {
            ACCENT.gamma_multiply(0.20)
        } else if resp.hovered() {
            Color32::from_rgb(30, 35, 50)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 9.0, bg);
        if selected {
            let bar = egui::Rect::from_min_size(rect.left_center() - Vec2::new(0.0, 9.0), Vec2::new(3.0, 18.0));
            ui.painter().rect_filled(bar, 2.0, ACCENT);
        }
        let color = if selected {
            Color32::WHITE
        } else if resp.hovered() {
            TEXT
        } else {
            WEAK
        };
        ui.painter().text(
            rect.left_center() + Vec2::new(16.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(15.0),
            color,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Rounded toggle switch.
pub fn toggle_ui(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = ui.spacing().interact_size.y * egui::vec2(1.9, 1.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, ""));

    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let radius = 0.5 * rect.height();
        let off_col = Color32::from_rgb(58, 65, 88);
        let track = if ui.is_enabled() {
            lerp_color(off_col, GREEN, how_on)
        } else {
            off_col.gamma_multiply(0.5)
        };
        ui.painter().rect_filled(rect, radius, track);
        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = egui::pos2(circle_x, rect.center().y);
        ui.painter().circle_filled(center, 0.72 * radius, Color32::WHITE);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn fmt_bytes(b: u64) -> String {
    const U: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", b, U[0])
    } else {
        format!("{:.1} {}", v, U[i])
    }
}

// ------------------------------------------------------------ dashboard widgets

pub fn load_color(percent: f32) -> Color32 {
    if percent < 60.0 {
        GREEN
    } else if percent < 85.0 {
        ORANGE
    } else {
        RED
    }
}

pub fn temp_color(celsius: f32) -> Color32 {
    if celsius < 60.0 {
        GREEN
    } else if celsius < 80.0 {
        ORANGE
    } else {
        RED
    }
}

fn arc_points(center: egui::Pos2, radius: f32, a0: f32, a1: f32) -> Vec<egui::Pos2> {
    let n = 64;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * (i as f32 / n as f32);
            center + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect()
}

/// 270-degree ring gauge with the percentage in the middle (`None` = no data).
pub fn gauge(ui: &mut egui::Ui, size: f32, value: Option<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let center = rect.center();
    let radius = size * 0.5 - 12.0;
    let a0 = 0.75 * std::f32::consts::PI;
    let span = 1.5 * std::f32::consts::PI;
    let thickness = 11.0;

    ui.painter().add(egui::Shape::line(
        arc_points(center, radius, a0, a0 + span),
        Stroke::new(thickness, Color32::from_rgb(36, 41, 58)),
    ));
    if let Some(v) = value {
        let f = (v / 100.0).clamp(0.0, 1.0);
        if f > 0.004 {
            ui.painter().add(egui::Shape::line(
                arc_points(center, radius, a0, a0 + span * f),
                Stroke::new(thickness, color),
            ));
        }
    }
    let text = match value {
        Some(v) => format!("{:.0}%", v),
        None => "—".to_string(),
    };
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(size * 0.24),
        TEXT,
    );
}

/// Scrolling history line (values are percentages 0..100).
pub fn sparkline(ui: &mut egui::Ui, width: f32, height: f32, data: &std::collections::VecDeque<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(21, 25, 36));
    if data.len() < 2 {
        return;
    }
    let max_points = crate::monitor::HIST as f32;
    let step = rect.width() / (max_points - 1.0);
    let n = data.len();
    let pts: Vec<egui::Pos2> = data
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.right() - (n - 1 - i) as f32 * step;
            let y = rect.bottom() - 3.0 - (rect.height() - 6.0) * (v / 100.0).clamp(0.0, 1.0);
            egui::pos2(x, y)
        })
        .collect();
    ui.painter().add(egui::Shape::line(pts, Stroke::new(1.8, color)));
}

// ------------------------------------------------------------ category navigation & help widgets

use std::collections::HashSet;

/// Category row of the sidebar. `expandable` categories show a chevron; single-page ones do not.
pub fn nav_header(ui: &mut egui::Ui, label: &str, open: bool, active: bool, expandable: bool) -> egui::Response {
    let size = Vec2::new(ui.available_width(), 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let highlight = active && !expandable;
        let bg = if highlight {
            ACCENT.gamma_multiply(0.20)
        } else if resp.hovered() || (active && expandable) {
            Color32::from_rgb(30, 35, 50)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 9.0, bg);
        if highlight {
            let bar = egui::Rect::from_min_size(rect.left_center() - Vec2::new(0.0, 9.0), Vec2::new(3.0, 18.0));
            ui.painter().rect_filled(bar, 2.0, ACCENT);
        }
        let color = if highlight {
            Color32::WHITE
        } else if active || resp.hovered() {
            TEXT
        } else {
            WEAK
        };
        ui.painter().text(
            rect.left_center() + Vec2::new(16.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(15.0),
            color,
        );
        if expandable {
            let c = rect.right_center() - Vec2::new(18.0, 0.0);
            let pts = if open {
                vec![c + Vec2::new(-5.0, -2.5), c + Vec2::new(0.0, 3.0), c + Vec2::new(5.0, -2.5)]
            } else {
                vec![c + Vec2::new(-2.5, -5.0), c + Vec2::new(3.0, 0.0), c + Vec2::new(-2.5, 5.0)]
            };
            ui.painter().add(egui::Shape::line(pts, Stroke::new(1.8, color)));
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Indented entry shown under an opened category.
pub fn sub_item(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let size = Vec2::new(ui.available_width(), 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if selected {
            ACCENT.gamma_multiply(0.20)
        } else if resp.hovered() {
            Color32::from_rgb(30, 35, 50)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 8.0, bg);
        let dot_color = if selected { ACCENT } else { Color32::from_rgb(70, 78, 102) };
        ui.painter().circle_filled(rect.left_center() + Vec2::new(22.0, 0.0), 3.0, dot_color);
        let color = if selected {
            Color32::WHITE
        } else if resp.hovered() {
            TEXT
        } else {
            WEAK
        };
        ui.painter().text(
            rect.left_center() + Vec2::new(36.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small round "?" button; toggles the explanation identified by `key`.
pub fn help_button(ui: &mut egui::Ui, open: &mut HashSet<String>, key: &str) {
    let is_open = open.contains(key);
    let (fill, text) = if is_open { (ACCENT, Color32::WHITE) } else { (ACCENT.gamma_multiply(0.18), ACCENT) };
    let r = ui.add(
        egui::Button::new(RichText::new("?").size(12.0).strong().color(text))
            .fill(fill)
            .rounding(10.0)
            .min_size(Vec2::new(22.0, 20.0)),
    );
    if r.on_hover_text("Простыми словами: что это и стоит ли включать").clicked() {
        if is_open {
            open.remove(key);
        } else {
            open.insert(key.to_string());
        }
    }
}

pub fn help_box(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(ACCENT.gamma_multiply(0.10))
        .rounding(8.0)
        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.30)))
        .inner_margin(Margin::same(10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(13.0));
        });
}

/// Collapsible "what is this tab" card at the top of a page.
pub fn intro_card(ui: &mut egui::Ui, id: &str, text: &str) {
    egui::Frame::none()
        .fill(ACCENT.gamma_multiply(0.10))
        .rounding(12.0)
        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.35)))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new("Что это и как пользоваться").strong().color(ACCENT))
                .id_source(id)
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(RichText::new(text).size(13.5));
                });
        });
    ui.add_space(8.0);
}
