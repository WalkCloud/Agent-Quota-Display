//! 单元格：一个圆环同时展示 5 小时（上弧）与每周（下弧）两个窗口，两段弧之间留出间隙。
//!
//! ```text
//!            ╭─────╮             环：外径 54pt，线宽 5.5pt，上弧短、下弧长，中间断开
//!          │ 78% 周 │           环心：最长周期（月→周→5h）的剩余 + 小字标注
//!            ╰─────╯
//!   ● GLM           max          名称 + 档位
//!   ● 5h     78%     22:38      上弧的图例 · 剩余 · 几点刷新
//!   ● 周      2%   周六08:38    下弧的图例 · 剩余 · 几点刷新
//! ```
//!
//! 所有尺寸单位是「点」，由 egui 按屏幕缩放比换算成像素，所以各种分辨率的屏幕上观感一致。

use egui::{Align2, Color32, Pos2, Rect, Vec2};

use crate::model::{Balance, Content, ProviderSnapshot, KEY_FIVE_HOUR, KEY_MONTHLY, KEY_WEEKLY};
use crate::util::reset_clock;
use super::fonts;
use crate::i18n::{tr, window_label};
use super::theme::{self, Pen, LOW, LOW_RED, WARN};

/// 单元格与面板的内边距。
/// 单元格宽度随语言：英文的时间串（Tomorrow 02:51）比中文宽，需要更宽的格子。
pub fn cell_w() -> f32 {
    match crate::i18n::lang() {
        crate::i18n::Lang::Zh => 104.0,
        crate::i18n::Lang::En => 132.0,
    }
}
pub const CELL_H: f32 = 104.0;
pub const CELL_GAP: f32 = 4.0;
pub const ROW_GAP: f32 = 4.0;
pub const PAD_X: f32 = 8.0;
pub const PAD_Y: f32 = 10.0;

/// 圆环外径与线宽。
const RING_D: f32 = 54.0;
const RING_W: f32 = 5.5;

/// 百分比列的右边界（时间列右对齐到单元格右缘，两者之间留空隙）。
const PCT_RIGHT: f32 = 52.0;

/// 名称行和两行数据的纵向中心（相对单元格顶边）。
const NAME_Y: f32 = 65.5;
const ROW_Y: [f32; 2] = [80.5, 95.5];

/// 两段弧的角度范围（度）。屏幕坐标 y 向下：-90° 是正上方，角度增大 = 顺时针。
/// 缺口开在右上方(-21°)和左上方(201°)各 [`GAP`] 度，所以上下两弧之间有一条清楚的间隙。
const GAP: f32 = 20.0;
/// 上弧：从左侧越过顶部到右侧，较短（约 126°）。
const ARC_FIVE: (f32, f32) = (201.0 + GAP / 2.0, 339.0 - GAP / 2.0);
/// 下弧：从右侧绕过底部回到左侧，较长（约 210°）。
const ARC_WEEKLY: (f32, f32) = (-21.0 + GAP / 2.0, 201.0 - GAP / 2.0);

/// 供应商品牌色。
pub fn provider_color(id: &str) -> Color32 {
    match id {
        "claude" => Color32::from_rgb(217, 119, 87),    // 陶土橙
        "codex" => Color32::from_rgb(176, 184, 200),    // 银灰
        "gemini" => Color32::from_rgb(77, 139, 245),    // 蓝
        // Grok 是黑白品牌：深色主题用近白、浅色主题用近黑，各自在自己的面板底色上醒目
        "grok" => match theme::mode() {
            theme::Mode::Dark => Color32::from_rgb(228, 230, 236),
            theme::Mode::Light => Color32::from_rgb(40, 44, 52),
        },
        "zhipu" => Color32::from_rgb(124, 106, 255),    // 蓝紫
        "kimi" => Color32::from_rgb(48, 209, 89),       // 绿
        "minimax" => Color32::from_rgb(255, 159, 67),   // 橙
        "volcengine" => Color32::from_rgb(40, 199, 172),// 青
        "bailian" => Color32::from_rgb(255, 106, 0),    // 阿里橙
        "siliconflow" => Color32::from_rgb(0, 150, 136),  // 硅基青
        "openrouter" => Color32::from_rgb(120, 120, 130), // 灰
        "stepfun" => Color32::from_rgb(0, 122, 255),     // 阶跃蓝
        "novita" => Color32::from_rgb(255, 149, 0),      // 橙
        "mimo" => Color32::from_rgb(255, 105, 0),        // 小米橙
        "mistral" => Color32::from_rgb(250, 80, 60),     // Mistral 橙红
        "deepseek" => Color32::from_rgb(77, 107, 254),  // 蓝
        _ => Color32::from_gray(160),
    }
}

/// 两个窗口各自的弧色：上弧（5 小时）提亮、下弧（周）压暗——同一个色系，但一眼分得清。
/// 圆环下面两行开头的图例圆点用的是同样的颜色。
pub fn window_colors(id: &str) -> (Color32, Color32) {
    let brand = provider_color(id);
    match theme::mode() {
        // 深色：上弧提亮、下弧压暗
        theme::Mode::Dark => (theme::mix(brand, Color32::WHITE, 0.38), theme::mix(brand, Color32::BLACK, 0.16)),
        // 浅色：上弧用品牌原色保证白底对比，下弧压暗区分
        theme::Mode::Light => (brand, theme::mix(brand, Color32::BLACK, 0.28)),
    }
}

pub fn provider_name(id: &str) -> &'static str {
    match id {
        "claude" => "Claude",
        "codex" => "Codex",
        "gemini" => "Gemini",
        "grok" => "Grok",
        "zhipu" => "GLM",
        "kimi" => "Kimi",
        "minimax" => "MiniMax",
        "volcengine" => tr("方舟", "Ark"),
        "bailian" => tr("百炼", "Bailian"),
        "siliconflow" => tr("硅基流动", "SiliconFlow"),
        "openrouter" => "OpenRouter",
        "stepfun" => tr("阶跃", "StepFun"),
        "novita" => "Novita",
        "mimo" => "MiMo",
        "mistral" => "Mistral",
        "deepseek" => "DeepSeek",
        _ => tr("未知", "Unknown"),
    }
}

/// 某个窗口此刻的剩余（0–100）；没有这个窗口返回 `None`。
fn remaining_of(snapshot: &ProviderSnapshot, key: &str, now: i64) -> Option<f64> {
    snapshot.window(key).map(|w| w.remaining_pct(now))
}

/// 一段弧：轨道 + 按剩余比例填充（带一点柔光），剩余 ≤ 20% 变红。
fn arc_fill(pen: &Pen, center: Pos2, sector: (f32, f32), remaining: Option<f64>, color: Color32) {
    let radius = (RING_D - RING_W) / 2.0;
    let low = remaining.is_some_and(|r| r <= LOW);
    let track = if low { theme::rgba(LOW_RED.r(), LOW_RED.g(), LOW_RED.b(), 0.17) } else { theme::fill_track() };
    theme::arc_band(pen, center, radius, RING_W, sector.0, sector.1, track, track);

    let Some(remaining) = remaining else { return };
    if remaining <= 0.3 {
        return;
    }
    let fill = if low { LOW_RED } else { color };
    let tip = theme::mix(fill, Color32::WHITE, 0.30);
    let end = sector.0 + (sector.1 - sector.0) * (remaining.clamp(0.0, 100.0) as f32 / 100.0);
    // 柔光仅深色：白底上柔光会发脏，浅色保持 crisp 的弧
    if matches!(theme::mode(), theme::Mode::Dark) {
        theme::arc_band(pen, center, radius, RING_W + 6.0, sector.0, end, theme::fade(fill, 0.11), theme::fade(tip, 0.11));
    }
    theme::arc_band(pen, center, radius, RING_W, sector.0, end, fill, tip);
}

/// 环心的大字：最长周期的剩余（月 → 周 → 5h），比一眼即逝的 5h 更有参考价值；
/// 附一个小字标注是哪一个窗口，避免和上下两条弧混淆。返回 (文字, 颜色, 字号, 标注)。
fn hero(snapshot: &ProviderSnapshot, now: i64) -> (String, Color32, f32, Option<String>) {
    let muted = theme::ink(0.30);
    match &snapshot.content {
        Content::Windows { windows } => {
            let pick = snapshot
                .window(KEY_MONTHLY)
                .or_else(|| snapshot.window(KEY_WEEKLY))
                .or_else(|| snapshot.window(KEY_FIVE_HOUR))
                .or_else(|| windows.first());
            match pick {
                Some(w) => {
                    let remaining = w.remaining_pct(now);
                    let color = if remaining <= LOW { LOW_RED } else { theme::ink(0.96) };
                    let caption = match w.key.as_str() {
                        KEY_MONTHLY => tr("月", "mo").to_string(),
                        KEY_WEEKLY => tr("周", "wk").to_string(),
                        KEY_FIVE_HOUR => "5h".to_string(),
                        _ => window_label(&w.label),
                    };
                    (format!("{}%", remaining.round() as i32), color, 13.5, Some(caption))
                }
                None => ("—".to_string(), muted, 13.5, None),
            }
        }
        Content::Balance(b) => (balance_text(b), theme::ink(0.96), 13.0, None),
        Content::Empty => ("—".to_string(), muted, 13.5, None),
    }
}

fn balance_text(b: &Balance) -> String {
    balance_text_lang(b, crate::i18n::lang())
}

fn balance_text_lang(b: &Balance, l: crate::i18n::Lang) -> String {
    let symbol = match b.currency.as_str() {
        "CNY" | "RMB" => "¥",
        "USD" => "$",
        "EUR" => "€",
        other => return format!("{other} {:.0}", b.amount),
    };
    let a = b.amount;
    if a >= 10_000.0 {
        match l {
            crate::i18n::Lang::Zh => format!("{symbol}{:.1}万", a / 10_000.0),
            crate::i18n::Lang::En => format!("{symbol}{:.1}k", a / 1000.0),
        }
    } else if a >= 100.0 || a < 0.0 {
        format!("{symbol}{a:.0}")
    } else {
        format!("{symbol}{a:.2}")
    }
}

/// 刷新时间那一格的文字和明暗。还没开始用的窗口没有重置时间，直接写"已满"。
fn clock_text(remaining: f64, resets_at: Option<i64>, now: i64) -> (String, f32) {
    if resets_at.is_none() && remaining >= 99.5 {
        return (tr("已满", "Full").to_string(), 0.40);
    }
    let text = reset_clock(resets_at, now, false);
    let alpha = if text == "—" { 0.26 } else { 0.58 };
    (text, alpha)
}

/// 圆环下面一行的内容：`window` = (剩余%, 刷新时间)；`None` = 没有这个窗口。
struct Row<'a> {
    y: f32,
    color: Color32,
    label: &'a str,
    window: Option<(f64, Option<i64>)>,
}

/// 圆环下面的一行：图例圆点 · 窗口名 · 剩余 · 刷新时间。
fn row(pen: &Pen, rect: Rect, row: Row<'_>, now: i64) {
    let Row { y, color, label, window } = row;
    let font = fonts::regular(10.0);
    let center = |x: f32| Pos2::new(x, rect.top() + y);

    match window {
        Some((r, resets_at)) => {
            let low = r <= LOW;
            let accent = if low { LOW_RED } else { color };
            pen.circle(center(rect.left() + 2.5), 2.25, accent);
            pen.text(center(rect.left() + 9.0), Align2::LEFT_CENTER, label, font.clone(), theme::ink(0.50));
            pen.text(
                center(rect.left() + PCT_RIGHT),
                Align2::RIGHT_CENTER,
                format!("{}%", r.round() as i32),
                fonts::semibold(10.0),
                if low { LOW_RED } else { theme::ink(0.92) },
            );
            let (text, alpha) = clock_text(r, resets_at, now);
            pen.text(center(rect.right()), Align2::RIGHT_CENTER, text, font, theme::ink(alpha));
        }
        None => {
            pen.circle(center(rect.left() + 2.5), 2.25, theme::ink(0.12));
            pen.text(center(rect.left() + 9.0), Align2::LEFT_CENTER, label, font.clone(), theme::ink(0.26));
            pen.text(center(rect.left() + PCT_RIGHT), Align2::RIGHT_CENTER, "—", font, theme::ink(0.26));
        }
    }
}

/// 额外窗口（月 / 积分 / 预算等）的一行：图例 + 名称 + 刷新时间。
/// 百分比已显示在环心，这里不再重复，长标签也不会和百分比挤在一起。
fn extra_row(pen: &Pen, rect: Rect, y: f32, color: Color32, label: &str, resets_at: Option<i64>, now: i64) {
    let cy = rect.top() + y;
    pen.circle(Pos2::new(rect.left() + 2.5, cy), 2.25, color);
    pen.text(Pos2::new(rect.left() + 9.0, cy), Align2::LEFT_CENTER, label, fonts::regular(10.0), theme::ink(0.50));
    let text = crate::util::reset_clock(resets_at, now, false);
    let alpha = if text == "—" { 0.26 } else { 0.58 };
    pen.text(Pos2::new(rect.right(), cy), Align2::RIGHT_CENTER, text, fonts::regular(10.0), theme::ink(alpha));
}

/// 画一个供应商单元格。`hot` = 鼠标正停在这一格上。
pub fn paint_cell(pen: &Pen, snapshot: &ProviderSnapshot, rect: Rect, now: i64, hot: bool) {
    if hot {
        pen.rounded(rect.expand2(Vec2::new(1.0, 2.0)), 14.0, theme::ink(0.05));
    }
    let center = Pos2::new(rect.center().x, rect.top() + RING_D / 2.0);
    let (color_five, color_weekly) = window_colors(&snapshot.provider);

    match &snapshot.content {
        Content::Windows { windows } if !windows.is_empty() => {
            let five = remaining_of(snapshot, KEY_FIVE_HOUR, now);
            let weekly = remaining_of(snapshot, KEY_WEEKLY, now);
            if five.is_none() && weekly.is_none() {
                // 只有别的窗口（比如月度）：整圈画这一档
                let remaining = windows[0].remaining_pct(now);
                arc_fill(pen, center, ARC_FIVE, Some(remaining), color_five);
                arc_fill(pen, center, ARC_WEEKLY, Some(remaining), color_five);
            } else {
                arc_fill(pen, center, ARC_FIVE, five, color_five);
                arc_fill(pen, center, ARC_WEEKLY, weekly, color_weekly);
            }
        }
        Content::Balance(_) => {
            // 余额型没有窗口：整圈用品牌色
            let color = provider_color(&snapshot.provider);
            let radius = (RING_D - RING_W) / 2.0;
            theme::arc_band(pen, center, radius, RING_W, ARC_FIVE.0, ARC_FIVE.1, theme::mix(color, Color32::WHITE, 0.2), color);
            theme::arc_band(pen, center, radius, RING_W, ARC_WEEKLY.0, ARC_WEEKLY.1, color, theme::mix(color, Color32::WHITE, 0.2));
        }
        Content::Empty | Content::Windows { .. } => {
            arc_fill(pen, center, ARC_FIVE, None, color_five);
            arc_fill(pen, center, ARC_WEEKLY, None, color_weekly);
        }
    }

    // 环心：最长周期剩余 + 小字标注
    let (text, color, size, caption) = hero(snapshot, now);
    match caption {
        Some(c) => {
            pen.text(center + Vec2::new(0.0, -3.0), Align2::CENTER_CENTER, text, fonts::semibold(size), color);
            pen.text(center + Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, c, fonts::regular(8.0), theme::ink(0.45));
        }
        None => pen.text(center + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, text, fonts::semibold(size), color),
    }

    // 名称 + 档位
    let name_y = rect.top() + NAME_Y;
    pen.circle(Pos2::new(rect.left() + 2.5, name_y), 2.5, provider_color(&snapshot.provider));
    pen.text(
        Pos2::new(rect.left() + 9.0, name_y),
        Align2::LEFT_CENTER,
        provider_name(&snapshot.provider),
        fonts::semibold(10.5),
        theme::ink(0.92),
    );
    if let Some(plan) = &snapshot.plan {
        pen.text(Pos2::new(rect.right(), name_y), Align2::RIGHT_CENTER, plan, fonts::regular(10.0), theme::ink(0.40));
    }

    // 圆环下面两行
    let draw_row = |y: f32, color: Color32, label: &str, w: Option<&crate::model::WindowQuota>| {
        row(
            pen,
            rect,
            Row { y, color, label, window: w.map(|w| (w.remaining_pct(now), w.resets_at)) },
            now,
        );
    };
    match &snapshot.content {
        Content::Windows { windows } => {
            let five = snapshot.window(KEY_FIVE_HOUR);
            let weekly = snapshot.window(KEY_WEEKLY);
            if five.is_none() && weekly.is_none() {
                // 只有别的窗口（月度 / 积分 / 预算）：整圈画第一档，下面列名称 + 刷新时间
                for (i, w) in windows.iter().take(2).enumerate() {
                    extra_row(pen, rect, ROW_Y[i], color_five, &window_label(&w.label), w.resets_at, now);
                }
            } else {
                draw_row(ROW_Y[0], color_five, tr("5h", "5h"), five);
                draw_row(ROW_Y[1], color_weekly, tr("周", "wk"), weekly);
            }
        }
        Content::Balance(b) => {
            let at = |y: f32| Pos2::new(rect.left() + 2.5, rect.top() + y);
            let font = fonts::regular(10.0);
            pen.circle(at(ROW_Y[0]), 2.25, provider_color(&snapshot.provider));
            pen.text(Pos2::new(rect.left() + 9.0, at(ROW_Y[0]).y), Align2::LEFT_CENTER, tr("余额", "Balance"), font.clone(), theme::ink(0.50));
            pen.text(
                Pos2::new(rect.right(), at(ROW_Y[0]).y),
                Align2::RIGHT_CENTER,
                balance_text(b),
                fonts::semibold(10.0),
                theme::ink(0.92),
            );
            if let Some(updated) = snapshot.updated {
                pen.text(
                    Pos2::new(rect.right(), at(ROW_Y[1]).y),
                    Align2::RIGHT_CENTER,
                    format!("{} {}", tr("更新", "Updated"), crate::util::clock_hm(updated)),
                    font,
                    theme::ink(0.40),
                );
            }
        }
        Content::Empty => {
            draw_row(ROW_Y[0], color_five, tr("5h", "5h"), None);
            draw_row(ROW_Y[1], color_weekly, tr("周", "wk"), None);
        }
    }

    // 角标：查询出错。完全没有数据 = 红；还留着上次的数据 = 黄（数据是旧的）。
    if snapshot.error.is_some() {
        let has_data = match &snapshot.content {
            Content::Windows { windows } => !windows.is_empty(),
            Content::Balance(_) => true,
            Content::Empty => false,
        };
        let badge = center + Vec2::new(20.0, -20.0);
        pen.circle_stroked(badge, 2.75, if has_data { WARN } else { LOW_RED }, egui::Stroke::new(1.5, theme::badge_ring()));
    }
}

/// 几个单元格排成几列几行。`columns` = 0 表示自动：≤5 家单行，更多则每行 4 个。
pub fn layout(cell_count: usize, columns: usize) -> (usize, usize) {
    let cells = cell_count.max(1);
    let cols = if columns > 0 {
        columns.min(cells)
    } else if cells <= 5 {
        cells
    } else {
        4
    };
    (cols, cells.div_ceil(cols))
}

/// 整个小组件的内容尺寸（不含窗口边框）。
pub fn content_size(cell_count: usize, columns: usize) -> Vec2 {
    let (cols, rows) = layout(cell_count, columns);
    Vec2::new(
        PAD_X * 2.0 + cols as f32 * cell_w() + (cols as f32 - 1.0) * CELL_GAP,
        PAD_Y * 2.0 + rows as f32 * CELL_H + (rows as f32 - 1.0) * ROW_GAP,
    )
}

/// 每行几个单元格（`columns` = 0 表示自动）。
pub fn columns_for(cell_count: usize, columns: usize) -> usize {
    layout(cell_count, columns).0
}

/// 第 `index` 个单元格的位置；`cols` 是每行的个数（见 [`columns_for`]）。
pub fn cell_rect(panel: Rect, index: usize, cols: usize) -> Rect {
    let (col, row) = (index % cols, index / cols);
    Rect::from_min_size(
        Pos2::new(panel.left() + PAD_X + col as f32 * (cell_w() + CELL_GAP), panel.top() + PAD_Y + row as f32 * (CELL_H + ROW_GAP)),
        Vec2::new(cell_w(), CELL_H),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_leave_a_gap_and_together_fill_the_ring() {
        // 上弧：左上缺口之后出发，到右上缺口之前结束（越过顶部）
        assert!((ARC_FIVE.0 - 211.0).abs() < 1e-3 && (ARC_FIVE.1 - 329.0).abs() < 1e-3);
        // 下弧：右上缺口之后出发，到左上缺口之前结束（绕过底部）
        assert!((ARC_WEEKLY.0 - -11.0).abs() < 1e-3 && (ARC_WEEKLY.1 - 191.0).abs() < 1e-3);
        // 两处缺口各 GAP 度：右侧 333° → 345°，左侧 195° → 207°
        assert!((ARC_WEEKLY.0 + 360.0 - ARC_FIVE.1 - GAP).abs() < 1e-3, "右侧缺口宽度不对");
        assert!((ARC_FIVE.0 - ARC_WEEKLY.1 - GAP).abs() < 1e-3, "左侧缺口宽度不对");
        // 两段弧加两个缺口正好一整圈
        let total = (ARC_FIVE.1 - ARC_FIVE.0) + (ARC_WEEKLY.1 - ARC_WEEKLY.0) + 2.0 * GAP;
        assert!((total - 360.0).abs() < 1e-3, "弧 + 缺口应正好一圈：{total}");
        // 上弧比下弧短
        assert!(ARC_FIVE.1 - ARC_FIVE.0 < ARC_WEEKLY.1 - ARC_WEEKLY.0);
        // 缺口在环上大约 5pt 宽，肉眼看得见
        let gap_pt = GAP.to_radians() * (RING_D - RING_W) / 2.0;
        assert!(gap_pt > 7.0 && gap_pt < 10.0, "缺口宽 {gap_pt:.1}pt");
    }

    #[test]
    fn layout_wraps_after_five() {
        assert_eq!(layout(4, 0), (4, 1));
        assert_eq!(layout(5, 0), (5, 1));
        assert_eq!(layout(8, 0), (4, 2));
        assert_eq!(layout(8, 3), (3, 3));
        let size = content_size(4, 0);
        assert!((size.x - (PAD_X * 2.0 + 4.0 * cell_w() + 3.0 * CELL_GAP)).abs() < 1e-3);
    }

    #[test]
    fn balance_amounts_stay_short_enough_for_the_ring() {
        let zh = |a: f64, c: &str| balance_text_lang(&Balance { amount: a, currency: c.into() }, crate::i18n::Lang::Zh);
        let en = |a: f64, c: &str| balance_text_lang(&Balance { amount: a, currency: c.into() }, crate::i18n::Lang::En);
        assert_eq!(zh(120.556, "CNY"), "¥121");
        assert_eq!(zh(8.5, "USD"), "$8.50");
        assert_eq!(zh(23_456.0, "CNY"), "¥2.3万");
        assert_eq!(en(23_456.0, "CNY"), "¥23.5k");
    }
}
