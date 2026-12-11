//! 悬停明细卡：鼠标停在某一家上时，在它下面展开完整信息——
//! 每个窗口的剩余、进度条、几点刷新和倒计时，外加失败原因和最近更新时间。
//! 出现和消失带一点淡入淡出。所有尺寸单位是「点」。

use std::sync::Arc;

use egui::{Align2, Color32, Galley, Pos2, Rect, Vec2};

use crate::fetch::interval_for;
use crate::model::{Content, ProviderSnapshot, WindowQuota, KEY_FIVE_HOUR, KEY_WEEKLY};
use crate::util::{clock_hm, countdown, reset_clock};
use super::cell::{provider_color, provider_name};
use super::fonts;
use crate::i18n::{tr, window_label};
use super::theme::{self, Pen, LOW, LOW_RED};

const CARD_W: f32 = 252.0;
const PAD: f32 = 14.0;
/// 卡片与面板之间的距离。
const GAP: f32 = 6.0;

/// 卡片从上到下的内容块。先建好再统一量高度、绘制，二者不会对不上。
enum Item {
    Header,
    Window { label: String, remaining: f64, resets_at: Option<i64>, color: Color32 },
    Balance { amount: String },
    Empty,
    Error(Arc<Galley>),
    Footer { updated: Option<i64>, interval: u64 },
}

impl Item {
    fn height(&self) -> f32 {
        match self {
            // 错误块上方留 4，下方留 6；页脚上方留 6
            Item::Header => 20.0,
            Item::Window { .. } => 62.0,
            Item::Balance { .. } => 30.0,
            Item::Empty => 24.0,
            Item::Error(galley) => galley.rect.height() + 20.0 + 10.0,
            Item::Footer { .. } => 18.0 + 6.0,
        }
    }
}

fn build(pen: &Pen, s: &ProviderSnapshot, now: i64) -> Vec<Item> {
    let color = provider_color(&s.provider);
    let mut items = vec![Item::Header];
    match &s.content {
        Content::Windows { windows } if !windows.is_empty() => {
            let mut push = |title: String, w: &WindowQuota| {
                items.push(Item::Window { label: title, remaining: w.remaining_pct(now), resets_at: w.resets_at, color });
            };
            if let Some(w) = s.window(KEY_FIVE_HOUR) {
                push(tr("5 小时额度", "5-hour limit").to_string(), w);
            }
            if let Some(w) = s.window(KEY_WEEKLY) {
                push(tr("每周额度", "Weekly limit").to_string(), w);
            }
            for w in s.extra_windows() {
                let title = match w.key.as_str() {
                    crate::model::KEY_MONTHLY => tr("每月额度", "Monthly limit").to_string(),
                    "credits" => tr("积分包", "Credit pack").to_string(),
                    _ => window_label(&w.label),
                };
                push(title, w);
            }
        }
        Content::Windows { .. } => items.push(Item::Empty),
        Content::Balance(b) => {
            let symbol = match b.currency.as_str() { "CNY" | "RMB" => "¥", "USD" => "$", c => c };
            items.push(Item::Balance { amount: format!("{symbol}{}", with_thousands(b.amount)) });
        }
        Content::Empty => items.push(Item::Empty),
    }
    if let Some(err) = &s.error {
        let galley = pen.layout(err, fonts::regular(10.5), LOW_RED, CARD_W - PAD * 2.0 - 26.0);
        items.push(Item::Error(galley));
    }
    items.push(Item::Footer { updated: s.updated, interval: interval_for(&s.provider) });
    items
}

/// "5 分钟" / "90 秒"。
fn cadence(seconds: u64) -> String {
    let n = if seconds >= 60 && seconds.is_multiple_of(60) { seconds / 60 } else { seconds };
    let unit = if seconds >= 60 && seconds.is_multiple_of(60) { tr("分钟", "min") } else { tr("秒", "s") };
    format!("{n} {unit}")
}

fn with_thousands(amount: f64) -> String {
    let text = if amount >= 100.0 { format!("{amount:.0}") } else { format!("{amount:.2}") };
    let (int, frac) = text.split_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((text.clone(), String::new()));
    let digits: Vec<char> = int.chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c);
    }
    out + &frac
}

/// 卡片该放在哪（面板坐标：原点 = 面板左上角）。
/// 横向尽量对准鼠标停的那一格；纵向默认在面板下面，贴近屏幕底部放不下就翻到面板上面。
pub fn place(
    pen: &Pen,
    s: &ProviderSnapshot,
    origin: Pos2,
    panel_size: Vec2,
    anchor: Rect,
    screen: Option<Vec2>,
    now: i64,
) -> Rect {
    let size = Vec2::new(CARD_W, height(pen, s, now));
    let x = if panel_size.x >= size.x {
        anchor.left().clamp(0.0, panel_size.x - size.x)
    } else if screen.is_none_or(|s| origin.x + size.x <= s.x) {
        0.0 // 面板比卡片窄（只启用了一两家）：往右伸；右边出屏就往左伸
    } else {
        panel_size.x - size.x
    };
    let below = panel_size.y + GAP;
    let fits_below = screen.is_none_or(|s| origin.y + below + size.y + GAP <= s.y);
    let y = if fits_below { below } else { -GAP - size.y };
    Rect::from_min_size(Pos2::new(x, y), size)
}

/// 卡片高度（随内容变化）。
pub fn height(pen: &Pen, s: &ProviderSnapshot, now: i64) -> f32 {
    PAD * 2.0 + build(pen, s, now).iter().map(Item::height).sum::<f32>()
}

/// 在 `pos`（左上角）画明细卡。`alpha` ∈ 0..1，用于淡入淡出。
pub fn show(pen: &Pen, pos: Pos2, s: &ProviderSnapshot, now: i64, alpha: f32) {
    let pen = pen.faded(alpha);
    let items = build(&pen, s, now);
    let h = PAD * 2.0 + items.iter().map(Item::height).sum::<f32>();
    let rect = Rect::from_min_size(pos, Vec2::new(CARD_W, h));
    theme::panel(&pen, rect, 18.0);

    let inner = rect.shrink(PAD);
    let (left, right) = (inner.left(), inner.right());
    let mut y = inner.top();
    let brand = provider_color(&s.provider);

    for item in &items {
        match item {
            Item::Header => {
                let cy = y + 9.0;
                pen.circle(Pos2::new(left + 3.0, cy), 3.0, brand);
                pen.text(Pos2::new(left + 12.0, cy), Align2::LEFT_CENTER, provider_name(&s.provider), fonts::semibold(12.5), theme::ink(0.95));
                if let Some(plan) = &s.plan {
                    let font = fonts::semibold(10.0);
                    let w = pen.text_width(plan, font.clone());
                    let pill = Rect::from_min_size(Pos2::new(right - w - 16.0, cy - 9.0), Vec2::new(w + 16.0, 18.0));
                    pen.rounded(pill, 9.0, theme::pill_bg(brand));
                    pen.text(Pos2::new(pill.center().x, cy), Align2::CENTER_CENTER, plan, font, theme::mix(brand, Color32::WHITE, 0.30));
                }
            }
            Item::Window { label, remaining, resets_at, color } => {
                let low = *remaining <= LOW;
                let accent = if low { LOW_RED } else { *color };
                // 标题行：窗口名 …… 剩余 xx%
                pen.text(Pos2::new(left, y + 8.0), Align2::LEFT_CENTER, label, fonts::regular(10.5), theme::ink(0.56));
                let number = format!("{}%", remaining.round() as i32);
                let number_font = fonts::semibold(13.0);
                let number_w = pen.text_width(&number, number_font.clone());
                pen.text(Pos2::new(right, y + 8.0), Align2::RIGHT_CENTER, number, number_font, if low { LOW_RED } else { theme::ink(0.95) });
                pen.text(
                    Pos2::new(right - number_w - 4.0, y + 8.0),
                    Align2::RIGHT_CENTER,
                    tr("剩余", "left"),
                    fonts::regular(10.0),
                    theme::ink(0.40),
                );
                // 进度条
                let track = Rect::from_min_size(Pos2::new(left, y + 22.0), Vec2::new(inner.width(), 4.0));
                pen.rounded(track, 2.0, if low { theme::rgba(LOW_RED.r(), LOW_RED.g(), LOW_RED.b(), 0.16) } else { theme::fill_track() });
                let w = inner.width() * (remaining.clamp(0.0, 100.0) / 100.0) as f32;
                if w > 2.0 {
                    theme::bar_gradient(&pen, Rect::from_min_size(track.min, Vec2::new(w, 4.0)), 2.0, theme::mix(accent, Color32::BLACK, 0.10), theme::mix(accent, Color32::WHITE, 0.30));
                }
                // 几点刷新 · 还有很久
                let (main, rest) = match resets_at {
                    None if *remaining >= 99.5 => (tr("额度是满的，开始使用后开始计时", "Full; timer starts on first use").to_string(), String::new()),
                    Some(t) if *t <= now => (tr("已重置", "Reset").to_string(), tr(" · 下次查询会更新", " · updates on next read").to_string()),
                    Some(t) => (
                        format!("{} {}", reset_clock(Some(*t), now, true), tr("刷新", "resets")),
                        format!(" · {} {}", tr("还有", "in"), countdown(Some(*t), now, true)),
                    ),
                    None => (tr("接口没有返回重置时间", "No reset time reported").to_string(), String::new()),
                };
                let font = fonts::regular(10.0);
                let w = pen.text_width(&main, font.clone());
                pen.text(Pos2::new(left, y + 37.0), Align2::LEFT_CENTER, main, font.clone(), theme::ink(0.50));
                if !rest.is_empty() {
                    pen.text(Pos2::new(left + w, y + 37.0), Align2::LEFT_CENTER, rest, font, theme::ink(0.34));
                }
            }
            Item::Balance { amount } => {
                pen.text(Pos2::new(left, y + 13.0), Align2::LEFT_CENTER, tr("账户余额", "Balance"), fonts::regular(10.5), theme::ink(0.56));
                pen.text(Pos2::new(right, y + 13.0), Align2::RIGHT_CENTER, amount, fonts::semibold(13.0), theme::ink(0.95));
            }
            Item::Empty => {
                pen.text(Pos2::new(left, y + 10.0), Align2::LEFT_CENTER, tr("还没有拿到数据", "No data yet"), fonts::regular(10.5), theme::ink(0.50));
            }
            Item::Error(galley) => {
                let box_h = galley.rect.height() + 14.0;
                pen.rounded(Rect::from_min_size(Pos2::new(left, y + 4.0), Vec2::new(inner.width(), box_h)), 8.0, theme::error_bg());
                pen.circle(Pos2::new(left + 8.0, y + 4.0 + box_h / 2.0), 2.5, LOW_RED);
                pen.painter.galley(Pos2::new(left + 17.0, y + 4.0 + 7.0), galley.clone(), theme::fade(LOW_RED, alpha));
            }
            Item::Footer { updated, interval } => {
                let left_text = match updated {
                    Some(t) => format!("{} {}", tr("更新于", "Updated"), clock_hm(*t)),
                    None => tr("还没有成功查询过", "No successful read yet").to_string(),
                };
                let cy = y + 13.0;
                pen.text(Pos2::new(left, cy), Align2::LEFT_CENTER, left_text, fonts::regular(10.0), theme::ink(0.34));
                pen.text(
                    Pos2::new(right, cy),
                    Align2::RIGHT_CENTER,
                    match crate::i18n::lang() {
                        crate::i18n::Lang::Zh => format!("每 {} 自动刷新", cadence(*interval)),
                        crate::i18n::Lang::En => format!("refreshes every {}", cadence(*interval)),
                    },
                    fonts::regular(10.0),
                    theme::ink(0.28),
                );
            }
        }
        y += item.height();
    }
}
