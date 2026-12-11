//! 应用主界面：桌面上一块圆角面板，里面一排（或多排）双弧圆环单元格。
//!
//! - 整块面板都能按住拖动，位置会记住；
//! - 右键是菜单：立即刷新 / 编辑配置 / 打开数据目录 / 退出；
//! - 鼠标停在哪一格，就在它下面展开明细卡。
//!
//! 窗口平时正好等于面板那么大，一点不挡桌面。只有悬停卡 / 右键菜单出现时，才临时向对应
//! 方向撑出一圈透明边距把它们装下，收起后再缩回去。
//!
//! 界面全部按「点」布局，egui 按屏幕缩放比换算成像素；另外可以在 config.toml 里用
//! `[display] zoom` 整体放大缩小，高分屏上觉得小可以调大。
//!
//! 这里的帧逻辑不依赖窗口后端：macOS 由 eframe 驱动，Windows 由平台层自己的消息循环驱动
//! （见 `platform::windows`），两边跑的是同一个 [`App::ui`]。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Timelike;

use egui::{Context, Id, Pos2, Rect, Response, Sense, Vec2, ViewportCommand};

use crate::config::{config_path, Config, FileStamp};
use crate::fetch::Bus;
use crate::model::{now as unix_now, ProviderSnapshot};
use crate::store::Position;
use crate::i18n::tr;
use crate::ui::{cell, detail, fonts, theme};

const RADIUS: f32 = 22.0;
/// 右键菜单大概占多大（据此把窗口往右下 / 左上撑开）。
const MENU_MARGIN: Vec2 = Vec2::new(190.0, 150.0);

/// 柔和阴影的模糊标准差和向下偏移（点）。平台层按这个模糊界面的不透明度轮廓。
pub const SHADOW_SIGMA: f32 = 7.0;
pub const SHADOW_DROP: f32 = 4.0;
/// 阴影向四周伸多远（点）：约 2σ，再远就淡得看不见了。
const SHADOW_REACH: f32 = 2.0 * SHADOW_SIGMA;

/// 配置文件最近一次读入的状态：空串 = 正常，否则是给用户看的错误说明。
pub type ConfigError = Arc<Mutex<String>>;

/// 面板四周的透明边距（点）。窗口 = 面板 + 边距。
#[derive(Clone, Copy, PartialEq, Debug)]
struct Margin {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Margin {
    const ZERO: Self = Self { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

    /// 面板的阴影需要的边距：四周 [`SHADOW_REACH`]，下方再多一个 [`SHADOW_DROP`]。
    const SHADOW: Self = Self { left: SHADOW_REACH, top: SHADOW_REACH, right: SHADOW_REACH, bottom: SHADOW_REACH + SHADOW_DROP };

    /// 把 `rect`（面板坐标，原点 = 面板左上角）完整装下还差多少边距，四周再留 `pad`、
    /// 下方再留 `drop`（阴影往下偏）。右 / 下只算"超出面板"的部分，避免把面板自身尺寸重复计入。
    fn around(rect: Rect, panel: Vec2, pad: f32, drop: f32) -> Self {
        Self {
            left: (pad - rect.left()).max(0.0).ceil(),
            top: (pad - rect.top()).max(0.0).ceil(),
            right: (rect.right() + pad - panel.x).max(0.0).ceil(),
            bottom: (rect.bottom() + pad + drop - panel.y).max(0.0).ceil(),
        }
    }

    fn max(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// 面板左上角在窗口坐标里的偏移。
    fn offset(self) -> Vec2 {
        Vec2::new(self.left, self.top)
    }

    fn size(self) -> Vec2 {
        Vec2::new(self.left + self.right, self.top + self.bottom)
    }
}

/// 右键菜单需要的边距：默认往右下撑；那边贴着屏幕边就改往左上撑，菜单会被窗口边界顶回来。
fn menu_margin(origin: Pos2, panel_size: Vec2, screen: Option<Vec2>) -> Margin {
    let room_right = screen.is_none_or(|s| origin.x + panel_size.x + MENU_MARGIN.x <= s.x);
    let room_below = screen.is_none_or(|s| origin.y + panel_size.y + MENU_MARGIN.y <= s.y);
    Margin {
        left: if room_right { 0.0 } else { MENU_MARGIN.x.ceil() },
        top: if room_below { 0.0 } else { MENU_MARGIN.y.ceil() },
        right: if room_right { MENU_MARGIN.x.ceil() } else { 0.0 },
        bottom: if room_below { MENU_MARGIN.y.ceil() } else { 0.0 },
    }
}

pub struct App {
    pub cfg: Arc<Mutex<Config>>,
    pub bus: Arc<Bus>,
    pub config_error: ConfigError,
    /// 强制展开某一格的明细（预览 / 截图用）。
    pub forced_hover: Option<String>,
    /// 强制缩放比（预览用；None = 跟随系统）。
    pub forced_ppp: Option<f32>,
    /// 阴影由平台层模糊界面的不透明度轮廓画出来（窗口要多留一圈边距）。
    pub soft_shadow: bool,
    /// 面板左上角在屏幕上的位置（点）。position.json 里记的就是它。
    panel_origin: Option<Pos2>,
    /// 当前（这一帧）用的边距。
    margin: Margin,
    /// 上一次发给系统的窗口大小与当时的边距。
    last_window: Option<(Vec2, Margin)>,
    /// 刚改过窗口位置 / 大小，等几帧让系统生效；这期间不用系统报告的位置反过来覆盖自己记的。
    settle_frames: u8,
    configured: bool,
    zoom_applied: bool,
    zoom_settle: u8,
    drag_origin: Option<(Pos2, Pos2)>,
    moved_by_drag: bool,
    menu_open: bool,
    last_mode: Option<theme::Mode>,
    /// 明细卡正在显示的那一格（面板坐标）和它的快照；淡出结束后清掉。
    card: Option<(Rect, ProviderSnapshot)>,
    /// 上次读配置文件时它的“版本”（修改时间 + 大小）。
    config_stamp: FileStamp,
}

impl App {
    pub fn new(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: ConfigError) -> Self {
        Self {
            cfg,
            bus,
            config_error,
            forced_hover: None,
            forced_ppp: None,
            soft_shadow: false,
            panel_origin: Position::load().map(|p| Pos2::new(p.x, p.y)),
            margin: Margin::ZERO,
            last_window: None,
            settle_frames: 0,
            configured: false,
            zoom_applied: false,
            zoom_settle: 0,
            drag_origin: None,
            moved_by_drag: false,
            menu_open: false,
            last_mode: None,
            card: None,
            config_stamp: FileStamp::of(&config_path()),
        }
    }

    /// 阴影交给平台层画（模糊界面的不透明度轮廓）：窗口四周从此常驻一圈阴影边距。
    pub fn soft_shadow(mut self) -> Self {
        self.soft_shadow = true;
        self.margin = Margin::SHADOW;
        self
    }

    /// 面板左上角现在在屏幕的哪里（点）。
    pub fn panel_origin(&self) -> Option<Pos2> {
        self.panel_origin
    }

    /// 面板左上角在 `panel_origin` 时，窗口左上角应该在的屏幕位置（点）。
    pub fn window_origin(&self, panel_origin: Pos2) -> Pos2 {
        panel_origin - if self.soft_shadow { Margin::SHADOW } else { Margin::ZERO }.offset()
    }

    /// 画一帧。`ui` 铺满整个窗口；窗口的移动 / 缩放通过 [`ViewportCommand`] 提给平台层。
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        // 配置文件改了就重新读（编辑器保存后一两秒内生效）。读不懂时保留旧配置，把错误画出来。
        if let Some((stamp, result)) = Config::reload_if_changed(self.config_stamp) {
            self.config_stamp = stamp;
            match result {
                Ok(config) => {
                    *self.cfg.lock().unwrap() = config;
                    *self.config_error.lock().unwrap() = String::new();
                }
                Err(e) => *self.config_error.lock().unwrap() = e,
            }
        }
        let config = self.cfg.lock().unwrap().clone();
        let config_error = self.config_error.lock().unwrap().clone();

        if !self.configured {
            self.configured = true;
            // 窗口的平台属性（贴在桌面层、点它不抢焦点、没有 Dock 图标）只需要设置一次
            crate::platform::on_window_ready();
        }
        self.apply_zoom(&ctx, config.display.zoom_factor());

        // 主题随时间（或配置强制）；变了就重设右键菜单样式
        let hour = chrono::Local::now().hour();
        let theme_cfg = std::env::var("AQD_THEME").unwrap_or_else(|_| config.display.theme.clone());
        let mode = match theme_cfg.trim() {
            "dark" => theme::Mode::Dark,
            "light" => theme::Mode::Light,
            _ => theme::mode_for_hour(hour),
        };
        theme::set_mode(mode);
        if self.last_mode != Some(mode) {
            self.last_mode = Some(mode);
            configure_style(&ctx, self.soft_shadow);
        }

        let now = unix_now();
        let ids = config.shown_providers();
        let cols = cell::columns_for(ids.len(), config.display.columns);
        let panel_size = cell::content_size(ids.len(), config.display.columns);
        let screen = ctx.input(|i| i.viewport().monitor_size);
        let dragging = self.drag_origin.is_some();

        // 面板在哪：以系统报告的窗口位置为准（拖动时、刚改过窗口时用我们自己记的）
        if !dragging && self.settle_frames == 0
            && let Some(reported) = ctx.input(|i| i.viewport().outer_rect)
        {
            self.panel_origin = Some(reported.min + self.margin.offset());
        }
        if self.settle_frames > 0 {
            self.settle_frames -= 1;
            ctx.request_repaint();
        }
        let Some(origin) = self.panel_origin else {
            ctx.request_repaint();
            return;
        };

        let ppp = ctx.input(|i| i.pixels_per_point);
        let pen = theme::Pen::new(ui.painter().clone(), ppp);
        // 缩放是下一帧才生效的，生效后要再发一次窗口尺寸，否则内容放大而窗口没放大
        if self.zoom_settle > 0 {
            self.zoom_settle -= 1;
            self.last_window = None;
        }

        // 鼠标停在哪一格（换算到面板坐标：原点 = 面板左上角）
        let pointer_in_panel = ctx
            .input(|i| i.pointer.interact_pos())
            .map(|p| p - self.margin.offset());
        let local = Rect::from_min_size(Pos2::ZERO, panel_size);
        let hit: Option<(usize, String)> = ids.iter().enumerate().find_map(|(index, id)| {
            let forced = self.forced_hover.as_deref() == Some(id.as_str());
            let over = !dragging && pointer_in_panel.is_some_and(|p| cell::cell_rect(local, index, cols).contains(p));
            (forced || over).then(|| (index, id.clone()))
        });

        // 悬停卡放在哪（面板坐标）。上一帧的卡还没淡完就继续沿用它的位置，免得淡出时被裁。
        if let Some((index, id)) = &hit {
            let snapshot = self.bus.snapshot_of(id).unwrap_or_else(|| ProviderSnapshot::new(id));
            let anchor = cell::cell_rect(local, *index, cols);
            let rect = detail::place(&pen, &snapshot, origin, panel_size, anchor, screen, now);
            self.card = Some((rect, snapshot));
        }
        let card_hovered = hit.is_some();

        // 需要多大的透明边距：阴影 + 悬停卡 + 右键菜单
        let base = if self.soft_shadow { Margin::SHADOW } else { Margin::ZERO };
        let (pad, drop) = if self.soft_shadow { (SHADOW_REACH, SHADOW_DROP) } else { (8.0, 0.0) };
        let mut want = self.card.as_ref().map_or(base, |(rect, _)| base.max(Margin::around(*rect, panel_size, pad, drop)));
        let menu_pressed = ctx.input(|i| i.pointer.secondary_down());
        if menu_pressed || self.menu_open {
            want = want.max(menu_margin(origin, panel_size, screen));
        }

        // 系统还没把窗口撑到位之前先不画卡（画了也会被窗口边界裁掉一截）
        let grown =
            (ctx.input(|i| i.viewport_rect().size()) - (panel_size + want.size())).length() < 1.0;
        let alpha = ctx.animate_bool_with_time(Id::unique("aqd-detail-card"), card_hovered && grown, 0.10);
        if !card_hovered && alpha < 0.01 {
            self.card = None;
        }

        // 窗口大小 / 位置：面板内容变了，或者边距变了
        let window_size = panel_size + want.size();
        if self.last_window != Some((window_size, want)) {
            self.last_window = Some((window_size, want));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin - want.offset()));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(window_size));
            self.settle_frames = 4;
            ctx.request_repaint();
        }
        self.margin = want;

        let panel = Rect::from_min_size(Pos2::ZERO + want.offset(), panel_size);
        theme::panel(&pen, panel, RADIUS);

        // 交互：面板本身负责拖动和右键；格子只负责显示
        let surface = ui.allocate_rect(panel, Sense::click_and_drag());
        self.handle_drag(&ctx, &surface);

        for (index, id) in ids.iter().enumerate() {
            let rect = cell::cell_rect(panel, index, cols);
            let snapshot = self.bus.snapshot_of(id).unwrap_or_else(|| ProviderSnapshot::new(id));
            let hot = hit.as_ref().is_some_and(|(i, _)| *i == index);
            cell::paint_cell(&pen, &snapshot, rect, now, hot);
        }

        surface.context_menu(|ui| {
            if ui.button(tr("立即刷新", "Refresh now")).clicked() {
                self.bus.force_all();
                ui.close();
            }
            ui.separator();
            if ui.button(tr("编辑配置", "Edit config")).clicked() {
                let _ = std::fs::create_dir_all(crate::config::data_dir());
                let _ = open::that(config_path());
                ui.close();
            }
            if ui.button(tr("打开数据目录", "Open data folder")).clicked() {
                crate::store::open_data_dir();
                ui.close();
            }
            if ui.button(tr("退出小组件", "Quit widget")).clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
        });
        self.menu_open = surface.context_menu_opened();

        // 悬停明细卡
        if alpha > 0.01 && let Some((rect, snapshot)) = &self.card {
            let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("aqd-detail-card-layer"));
            let card_pen = theme::Pen::new(ctx.layer_painter(layer), ppp);
            let pos = Pos2::new(panel.left() + rect.left(), panel.top() + rect.top());
            detail::show(&card_pen, pos, snapshot, now, alpha);
        }

        // 提示文字（配置有误 / 一家都没启用时画在面板里）
        if !config_error.is_empty() || ids.is_empty() {
            let text = match config_error.lines().next().filter(|s| !s.is_empty()) {
                Some(first) => format!("{first}\n{}", tr("右键 → 编辑配置", "right-click → Edit config")),
                None => tr("还没有启用任何供应商\n右键 → 编辑配置，填好 Key 就会显示", "No providers enabled yet\nright-click → Edit config and add keys").to_string(),
            };
            let galley = pen.layout(&text, fonts::regular(10.5), theme::ink(0.62), (panel.width() - 20.0).max(40.0));
            let pos = panel.center() - galley.rect.size() / 2.0;
            pen.painter.galley(pos, galley, theme::ink(0.62));
        }

        // 刷新时间每秒走一格；悬停卡 / 菜单开着时也跟着动
        ctx.request_repaint_after(Duration::from_millis(1000));
    }

    /// 预览用：直接指定面板放在屏幕的哪里。
    pub fn set_panel_origin(&mut self, pos: Pos2) {
        self.panel_origin = Some(pos);
    }

    /// 按住拖动：面板跟着鼠标走。以按下那一刻的位置为基准直接算目标位置，
    /// 窗口跟不跟得上鼠标都不会漂。
    fn handle_drag(&mut self, ctx: &Context, surface: &Response) {
        if surface.drag_started() {
            self.drag_origin = ctx.input(|i| i.pointer.press_origin()).zip(self.panel_origin);
        }
        let Some((press, start)) = self.drag_origin else { return };
        if let Some(pointer) = ctx.input(|i| i.pointer.interact_pos()) {
            let target = start + (pointer - press);
            if target != start {
                self.panel_origin = Some(target);
                self.moved_by_drag = true;
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(target - self.margin.offset()));
            }
        }
        if surface.drag_stopped() {
            if self.moved_by_drag && let Some(p) = self.panel_origin {
                Position::save(p.x, p.y);
            }
            self.drag_origin = None;
            self.moved_by_drag = false;
        }
    }

    /// 显示缩放：在系统缩放比的基础上乘以配置的倍数。
    fn apply_zoom(&mut self, ctx: &Context, zoom: f32) {
        if let Some(forced) = self.forced_ppp {
            if (ctx.pixels_per_point() - forced).abs() > 0.001 {
                ctx.set_pixels_per_point(forced);
                self.zoom_settle = 2;
            }
            return;
        }
        let native = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
        if (zoom - 1.0).abs() < 0.001 {
            if self.zoom_applied {
                ctx.set_pixels_per_point(native);
                self.zoom_applied = false;
                self.zoom_settle = 2;
            }
        } else {
            let target = native * zoom;
            if (ctx.pixels_per_point() - target).abs() > 0.001 {
                ctx.set_pixels_per_point(target);
                self.zoom_settle = 2;
            }
            self.zoom_applied = true;
        }
    }
}

/// macOS 走 eframe：帧逻辑与 Windows 共用 [`App::ui`]，这里只做委托。
#[cfg(target_os = "macos")]
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        App::ui(self, ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // 完全透明
    }
}

/// 创建 NativeOptions：透明、无边框，初始大小 = 面板，位置记忆。
#[cfg(target_os = "macos")]
pub fn native_options(panel_size: Vec2) -> eframe::NativeOptions {
    native_options_at(panel_size, Position::load().map(|p| Pos2::new(p.x, p.y)))
}

/// 同 [`native_options`]，但可以指定初始位置（预览用）。
#[cfg(target_os = "macos")]
pub fn native_options_at(panel_size: Vec2, position: Option<Pos2>) -> eframe::NativeOptions {
    let mut viewport = egui::ViewportBuilder::default()
        .with_transparent(true)
        .with_decorations(false)
        .with_app_id("agent-quota-display")
        .with_inner_size(panel_size);
    if let Some(pos) = position {
        viewport = viewport.with_position([pos.x, pos.y]);
    }
    eframe::NativeOptions { viewport, ..Default::default() }
}

/// 预览 / 截图用的开关（`--demo`）。
#[derive(Default)]
pub struct Preview {
    /// 强制展开某一格的明细（供应商 id）。
    pub hover: Option<String>,
    /// 强制缩放比（None = 跟随系统）。
    pub ppp: Option<f32>,
    /// 强制面板放在屏幕的哪里（点）。
    pub position: Option<Pos2>,
}

impl Preview {
    /// 从环境变量读：`AQD_HOVER=<供应商>`、`AQD_PPP=2`、`AQD_POS=x,y`。
    pub fn from_env() -> Self {
        let hover = std::env::var("AQD_HOVER").ok().filter(|s| !s.is_empty());
        let ppp = std::env::var("AQD_PPP").ok().and_then(|s| s.trim().parse::<f32>().ok()).filter(|v| *v > 0.0);
        let position = std::env::var("AQD_POS").ok().and_then(|s| {
            let (x, y) = s.split_once(',')?;
            Some(Pos2::new(x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
        });
        Self { hover, ppp, position }
    }
}

/// 装字体：内置的 Inter，加上系统字体（中文等由系统补上）。
pub fn install_fonts(ctx: &Context) {
    fonts::install(ctx);
    system_fonts::install(ctx);
}

/// 系统字体回退。eframe 自己会装；Windows 不走 eframe，由平台层调用。
#[cfg(target_os = "macos")]
mod system_fonts {
    pub fn install(_ctx: &egui::Context) {}
}

#[cfg(not(target_os = "macos"))]
mod system_fonts {
    use std::sync::Arc;

    pub fn install(ctx: &egui::Context) {
        ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
    }
}

/// 右键菜单的样式：深色、圆角、细描边，字体跟界面一致。
/// 菜单的阴影：平台层会模糊界面轮廓时交给它（柔和、贴着圆角），否则 egui 自己垫一块。
fn configure_style(ctx: &Context, soft_shadow: bool) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.global_style_mut(|style| {
        style.text_styles.insert(egui::TextStyle::Body, fonts::regular(12.0));
        style.text_styles.insert(egui::TextStyle::Button, fonts::regular(12.0));
        style.visuals.window_fill = theme::menu_fill();
        style.visuals.window_stroke = egui::Stroke::new(0.75, theme::ink(0.10));
        style.visuals.window_corner_radius = egui::epaint::CornerRadius::same(10);
        style.visuals.menu_corner_radius = egui::epaint::CornerRadius::same(10);
        style.visuals.window_shadow = if soft_shadow {
            egui::epaint::Shadow::NONE
        } else {
            egui::epaint::Shadow { offset: [0, 10], blur: 18, spread: 0, color: egui::Color32::from_black_alpha(120) }
        };
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.item_spacing = egui::vec2(6.0, 2.0);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.visuals.widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
        style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        style.visuals.widgets.hovered.bg_fill = theme::ink(0.10);
        style.visuals.widgets.hovered.weak_bg_fill = theme::ink(0.07);
        style.visuals.widgets.active.bg_fill = theme::ink(0.10);
        style.visuals.widgets.active.weak_bg_fill = theme::ink(0.07);
        style.visuals.widgets.inactive.fg_stroke.color = theme::ink(0.88);
        style.visuals.widgets.hovered.fg_stroke.color = theme::ink(0.97);
        style.visuals.widgets.active.fg_stroke.color = theme::ink(0.97);
    });
}
