//! 悬停明细卡：展开某一家供应商的完整额度信息（含月度等额外窗口、失败原因）。

use egui::{Color32, Context, Id, Pos2, Rect, Stroke, Vec2};

use crate::model::{Content, ProviderSnapshot, KEY_FIVE_HOUR, KEY_WEEKLY};
use crate::ui::cell::{provider_color, provider_name};

const CARD_W: f32 = 240.0;
const LOW_RED: Color32 = Color32::from_rgb(255, 69, 59);

fn bar(ui: &mut egui::Ui, remaining: f32, color: Color32) {
    let height = 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, height / 2.0, Color32::from_white_alpha(33));
    let tint = if remaining <= 20.0 { LOW_RED } else { color };
    let w = rect.width() * (remaining.clamp(0.0, 100.0) / 100.0);
    if w > 1.0 {
        painter.rect_filled(Rect::from_min_size(rect.left_top(), Vec2::new(w, height)), height / 2.0, tint);
    }
}

fn window_row(ui: &mut egui::Ui, snapshot: &ProviderSnapshot, key: &str, now: i64, color: Color32) {
    let Some(w) = snapshot.window(key) else { return };
    let remaining = w.remaining_pct(now);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(&w.label).size(12.0).strong());
        bar(ui, remaining as f32, color);
        ui.label(egui::RichText::new(format!("{}%", remaining as i32)).size(12.0).monospace());
    });
    let cd = crate::util::countdown(w.resets_at, now, false);
    if !cd.is_empty() {
        ui.label(
            egui::RichText::new(format!("{}重置", cd.trim_end_matches('后')))
                .size(10.0)
                .color(Color32::from_gray(150)),
        );
    }
}

fn extra_row(ui: &mut egui::Ui, label: &str, remaining: f64, resets_at: Option<i64>, now: i64, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(12.0).strong());
        bar(ui, remaining as f32, color);
        ui.label(egui::RichText::new(format!("{}%", remaining as i32)).size(12.0).monospace());
    });
    let cd = crate::util::countdown(resets_at, now, false);
    if !cd.is_empty() {
        ui.label(
            egui::RichText::new(format!("{}重置", cd.trim_end_matches('后')))
                .size(10.0)
                .color(Color32::from_gray(150)),
        );
    }
}

/// 在触发的格子下方弹出明细卡。
pub fn show(ctx: &Context, snapshot: &ProviderSnapshot, anchor: Rect, now: i64) {
    let color = provider_color(&snapshot.provider);
    egui::Area::new(Id::unique(("quota-detail", snapshot.provider.as_str())))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(anchor.left(), anchor.bottom() + 6.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(Color32::from_rgba_unmultiplied(24, 24, 26, 248))
                .stroke(Stroke::new(0.5, Color32::from_white_alpha(20)))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_width(CARD_W);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(provider_name(&snapshot.provider))
                                .size(14.0)
                                .strong()
                                .color(color),
                        );
                        if let Some(plan) = &snapshot.plan {
                            ui.label(egui::RichText::new(plan.clone()).size(11.0).color(Color32::from_gray(160)));
                        }
                    });
                    ui.add_space(4.0);

                    match &snapshot.content {
                        Content::Windows { windows } if !windows.is_empty() => {
                            window_row(ui, snapshot, KEY_FIVE_HOUR, now, color);
                            window_row(ui, snapshot, KEY_WEEKLY, now, color);
                            for w in snapshot.extra_windows() {
                                extra_row(ui, &w.label, w.remaining_pct(now), w.resets_at, now, color);
                            }
                        }
                        Content::Balance(b) => {
                            let sym = match b.currency.as_str() { "CNY" => "¥", "USD" => "$", c => c };
                            ui.label(egui::RichText::new(format!("余额 {sym}{:.2}", b.amount)).size(13.0));
                        }
                        _ => {
                            ui.label(egui::RichText::new("还没有数据").size(12.0).color(Color32::from_gray(150)));
                        }
                    }

                    if let Some(err) = &snapshot.error {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(err.clone()).size(10.0).color(Color32::from_rgb(255, 105, 97)));
                    }
                    if let Some(updated) = snapshot.updated {
                        let ago = now - updated;
                        let text = if ago < 60 {
                            "刚刚更新".to_string()
                        } else if ago < 3600 {
                            format!("{} 分钟前更新", ago / 60)
                        } else {
                            format!("{} 小时前更新", ago / 3600)
                        };
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(text).size(10.0).color(Color32::from_gray(120)));
                    }
                });
        });
}
