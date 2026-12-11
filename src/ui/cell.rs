//! 双弧圆环单元格：一个圆同时展示 5 小时（上弧）与每周（下弧）两个窗口。

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, Vec2};

use crate::model::{Content, ProviderSnapshot, KEY_FIVE_HOUR, KEY_WEEKLY};

/// 单元格布局常量。
pub const CELL_W: f32 = 76.0;
pub const RING_D: f32 = 46.0;
pub const PAD: f32 = 10.0;
const LINE_W: f32 = 5.0;

/// 剩余 ≤ 20% 变红。
const LOW_RED: Color32 = Color32::from_rgb(255, 69, 59);

/// 供应商品牌色（按展示顺序）。
pub fn provider_color(id: &str) -> Color32 {
    match id {
        "claude" => Color32::from_rgb(217, 120, 87),   // 陶土橙
        "codex" => Color32::from_rgb(219, 224, 235),   // 银灰
        "gemini" => Color32::from_rgb(77, 140, 245),   // 蓝
        "zhipu" => Color32::from_rgb(108, 92, 231),    // 蓝紫
        "kimi" => Color32::from_rgb(48, 209, 89),      // 绿
        "minimax" => Color32::from_rgb(255, 159, 67),  // 橙
        "volcengine" => Color32::from_rgb(255, 92, 92),// 红
        "deepseek" => Color32::from_rgb(77, 107, 254), // DeepSeek 蓝
        _ => Color32::from_rgb(160, 160, 170),
    }
}

pub fn provider_name(id: &str) -> &'static str {
    match id {
        "claude" => "Claude",
        "codex" => "Codex",
        "gemini" => "Gemini",
        "zhipu" => "GLM",
        "kimi" => "Kimi",
        "minimax" => "MiniMax",
        "volcengine" => "方舟",
        "deepseek" => "DeepSeek",
        _ => "未知",
    }
}

/// 画一段圆弧（环形扇区，用 Mesh 三角带填充，两端加圆头）。
fn ring_segment(painter: &Painter, center: Pos2, radius: f32, start_deg: f32, end_deg: f32, color: Color32) {
    if end_deg <= start_deg {
        return;
    }
    let span = end_deg - start_deg;
    let steps = ((span / 4.0).ceil() as usize).clamp(2, 240);
    let outer = radius - LINE_W / 2.0;
    let inner = outer - LINE_W;

    let mut mesh = egui::Mesh::default();
    for i in 0..=steps {
        let a = (start_deg + span * i as f32 / steps as f32).to_radians();
        let (cos, sin) = (a.cos(), a.sin());
        let idx = mesh.vertices.len() as u32;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + Vec2::new(outer * cos, outer * sin),
            uv: egui::epaint::WHITE_UV,
            color,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + Vec2::new(inner * cos, inner * sin),
            uv: egui::epaint::WHITE_UV,
            color,
        });
        if i > 0 {
            let base = idx - 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    painter.add(egui::Shape::Mesh(std::sync::Arc::new(mesh)));
    // 两端圆头
    for a in [start_deg, end_deg] {
        let r = a.to_radians();
        let mid = radius - LINE_W / 2.0;
        painter.circle_filled(center + Vec2::new(mid * r.cos(), mid * r.sin()), LINE_W / 2.0, color);
    }
}

/// 单个窗口的填充弧段角度范围。
/// 上弧（5h）：-156° → -24°（132°）；下弧（周）：-18° → 198°（216°）；段间 6° 缺口。
fn sector(key: &str) -> (f32, f32) {
    if key == KEY_FIVE_HOUR { (-156.0, -24.0) } else { (-18.0, 198.0) }
}

fn arc_fill(painter: &Painter, center: Pos2, radius: f32, key: &str, remaining: Option<f32>, color: Color32) {
    let (start, end) = sector(key);
    // 预乘白色的 13%：轨道
    let track = Color32::from_rgba_premultiplied(33, 33, 33, 33);
    ring_segment(painter, center, radius, start, end, track);
    let Some(remaining) = remaining else { return };
    let span = end - start;
    let fill_end = start + span * (remaining.clamp(0.0, 100.0) / 100.0);
    if fill_end > start + 0.5 {
        let tint = if remaining <= 20.0 { LOW_RED } else { color };
        ring_segment(painter, center, radius, start, fill_end, tint);
    }
}

/// 环心图标。
fn draw_icon(painter: &Painter, center: Pos2, id: &str, radius: f32) {
    let white = Color32::WHITE;
    match id {
        // Claude：六辐星芒
        "claude" => {
            let r = radius * 0.42;
            for a in 0..3 {
                let ang = (a as f32) * 60.0_f32.to_radians();
                let (dx, dy) = (r * ang.cos(), r * ang.sin());
                painter.line_segment([center - Vec2::new(dx, dy), center + Vec2::new(dx, dy)], Stroke::new(1.8, white));
            }
        }
        // Codex：</>
        "codex" => {
            let s = radius * 0.34;
            let sw = Stroke::new(1.7, white);
            painter.line_segment([center + Vec2::new(-s, -s * 0.75), center + Vec2::new(-s * 1.8, 0.0)], sw);
            painter.line_segment([center + Vec2::new(-s * 1.8, 0.0), center + Vec2::new(-s, s * 0.75)], sw);
            painter.line_segment([center + Vec2::new(s, -s * 0.75), center + Vec2::new(s * 1.8, 0.0)], sw);
            painter.line_segment([center + Vec2::new(s * 1.8, 0.0), center + Vec2::new(s, s * 0.75)], sw);
            painter.line_segment([center + Vec2::new(s * 0.35, -s * 0.9), center + Vec2::new(-s * 0.35, s * 0.9)], sw);
        }
        // Gemini：四角星光（菱形星）
        "gemini" => {
            let r = radius * 0.46;
            let k = r * 0.18;
            let pts = vec![
                center + Vec2::new(0.0, -r),
                center + Vec2::new(k, -k),
                center + Vec2::new(r, 0.0),
                center + Vec2::new(k, k),
                center + Vec2::new(0.0, r),
                center + Vec2::new(-k, k),
                center + Vec2::new(-r, 0.0),
                center + Vec2::new(-k, -k),
            ];
            painter.add(egui::Shape::convex_polygon(pts, white, Stroke::NONE));
        }
        // 其余用首字母
        _ => {
            let ch = match id {
                "zhipu" => "Z",
                "kimi" => "K",
                "minimax" => "M",
                "volcengine" => "火",
                "deepseek" => "D",
                _ => "?",
            };
            painter.text(
                center,
                Align2::CENTER_CENTER,
                ch,
                FontId::proportional(radius * 0.62),
                white,
            );
        }
    }
}

/// 单行小字："5h 62% · 3时12分"。
fn window_line(snapshot: &ProviderSnapshot, key: &str, label: &str, now: i64) -> String {
    match snapshot.window(key) {
        Some(w) => {
            let remaining = w.remaining_pct(now);
            let cd = crate::util::countdown(w.resets_at, now, true); // 窄单元格去掉"后"
            format!("{label} {}%·{}", remaining as i32, cd)
        }
        None => format!("{label} —"),
    }
}

/// 画一个供应商单元格，返回这块区域的响应（悬停 / 点击用）。
pub fn paint_cell(
    ui: &mut egui::Ui,
    snapshot: &ProviderSnapshot,
    rect: Rect,
    now: i64,
) -> Response {
    let painter = ui.painter_at(rect);
    let color = provider_color(&snapshot.provider);
    let center = Pos2::new(rect.center().x, rect.top() + PAD + RING_D / 2.0);
    let radius = RING_D / 2.0;

    match &snapshot.content {
        Content::Windows { windows } => {
            // 上弧：5h；下弧：周；其余窗口只进悬停明细
            let five = windows.iter().find(|w| w.key == KEY_FIVE_HOUR);
            let weekly = windows.iter().find(|w| w.key == KEY_WEEKLY);
            if five.is_none() && weekly.is_none() {
                // 只有其他窗口（如月度）：整圈画第一档
                if let Some(w) = windows.first() {
                    ring_segment(&painter, center, radius, -180.0, 180.0, Color32::from_rgba_premultiplied(33, 33, 33, 33));
                    let remaining = w.remaining_pct(now) as f32;
                    let tint = if remaining <= 20.0 { LOW_RED } else { color };
                    ring_segment(&painter, center, radius, -180.0, -180.0 + 360.0 * remaining / 100.0, tint);
                } else {
                    ring_segment(&painter, center, radius, -180.0, 180.0, Color32::from_rgba_premultiplied(33, 33, 33, 33));
                }
            } else {
                arc_fill(&painter, center, radius, KEY_FIVE_HOUR, five.map(|w| w.remaining_pct(now) as f32), color);
                arc_fill(&painter, center, radius, KEY_WEEKLY, weekly.map(|w| w.remaining_pct(now) as f32), color);
            }
        }
        Content::Balance(_) => {
            // 余额：整圈品牌色
            ring_segment(&painter, center, radius, -180.0, 180.0, color);
        }
        Content::Empty => {
            ring_segment(&painter, center, radius, -180.0, 180.0, Color32::from_rgba_premultiplied(33, 33, 33, 33));
        }
    }
    draw_icon(&painter, center, &snapshot.provider, radius);

    // 环下两行小字
    let text_y = rect.top() + PAD + RING_D + 4.0;
    match &snapshot.content {
        Content::Windows { .. } => {
            painter.text(
                Pos2::new(rect.center().x, text_y),
                Align2::CENTER_TOP,
                window_line(snapshot, KEY_FIVE_HOUR, "5h", now),
                FontId::proportional(9.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 158),
            );
            painter.text(
                Pos2::new(rect.center().x, text_y + 13.0),
                Align2::CENTER_TOP,
                window_line(snapshot, KEY_WEEKLY, "周", now),
                FontId::proportional(9.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 158),
            );
        }
        Content::Balance(b) => {
            let sym = match b.currency.as_str() { "CNY" => "¥", "USD" => "$", c => c };
            painter.text(
                Pos2::new(rect.center().x, text_y),
                Align2::CENTER_TOP,
                format!("{sym}{:.2}", b.amount),
                FontId::proportional(10.0),
                Color32::WHITE,
            );
            painter.text(
                Pos2::new(rect.center().x, text_y + 13.0),
                Align2::CENTER_TOP,
                "余额",
                FontId::proportional(9.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 158),
            );
        }
        Content::Empty => {
            painter.text(
                Pos2::new(rect.center().x, text_y),
                Align2::CENTER_TOP,
                "—",
                FontId::proportional(10.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 120),
            );
        }
    }

    let mut response = ui.allocate_rect(rect, Sense::hover());
    if let Some(err) = &snapshot.error {
        // 出错的供应商：环心图标右侧加一个小红点
        painter.circle_filled(Pos2::new(rect.right() - 4.0, rect.top() + 6.0), 3.0, LOW_RED);
        response = response.on_hover_text(err.clone());
    }
    response
}

/// 整个小组件的内容尺寸。
pub fn content_size(cell_count: usize, columns: usize) -> Vec2 {
    if cell_count == 0 {
        return Vec2::new(CELL_W + PAD * 2.0, cell_height());
    }
    let cols = if columns > 0 { columns.min(cell_count) } else if cell_count <= 5 { cell_count } else { 4 };
    let rows = cell_count.div_ceil(cols);
    Vec2::new(
        cols as f32 * CELL_W + (cols as f32 - 1.0) * 8.0 + PAD * 2.0,
        rows as f32 * cell_height() + (rows as f32 - 1.0) * 6.0 + PAD * 2.0,
    )
}

pub fn cell_height() -> f32 {
    PAD + RING_D + 4.0 + 26.0 + PAD
}
