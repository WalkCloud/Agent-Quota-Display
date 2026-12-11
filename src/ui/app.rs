//! 应用主界面：透明圆角面板上一排（或多排）双弧圆环单元格。
//! 拖动移动、右键菜单（立即刷新 / 编辑配置 / 打开数据目录 / 退出）、悬停展开明细。

use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, Context, FontId, Pos2, Rect, Sense, ViewportCommand};

use crate::config::{config_path, Config};
use crate::fetch::Bus;
use crate::model::{now as unix_now, ProviderSnapshot};
use crate::store::Position;
use crate::ui::cell;
use crate::ui::detail;
use crate::ui::fonts;

pub struct App {
    pub cfg: Arc<Mutex<Config>>,
    pub bus: Arc<Bus>,
    pub config_error: String,
    last_size: Option<egui::Vec2>,
    configured_window: bool,
}

impl App {
    pub fn new(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: String) -> Self {
        Self { cfg, bus, config_error, last_size: None, configured_window: false }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx: Context = ui.ctx().clone();

        // 窗口平台属性（桌面层级 / Accessory）只需设置一次
        if !self.configured_window {
            self.configured_window = true;
            crate::platform::apply_desktop_window_attributes();
        }

        let now = unix_now();
        let config = self.cfg.lock().unwrap().clone();
        let ids = config.shown_providers();
        let columns = config.display.columns;
        let wanted = cell::content_size(ids.len(), columns);

        // 尺寸变化时更新窗口（位置不动）
        if self.last_size != Some(wanted) {
            self.last_size = Some(wanted);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(wanted));
        }

        let full = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(full, 22.0, Color32::from_rgba_premultiplied(24, 24, 26, 232));
        painter.rect_stroke(
            full,
            22.0,
            egui::Stroke::new(0.5, Color32::from_rgba_premultiplied(20, 20, 20, 20)),
            egui::StrokeKind::Inside,
        );

        // 拖动移动整个窗口
        let drag_area = ui.allocate_rect(full, Sense::click_and_drag());
        if drag_area.dragged() {
            let delta = drag_area.drag_delta();
            if delta != egui::Vec2::ZERO {
                let cur = ctx.input(|i| i.viewport().outer_rect).map(|r| r.left_top());
                if let Some(p) = cur {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(p + delta));
                }
            }
        }
        if drag_area.drag_stopped()
            && let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
                Position::save(r.left_top().x, r.left_top().y);
            }

        // 单元格布局
        let cols = if columns > 0 {
            columns.min(ids.len().max(1))
        } else if ids.len() <= 5 {
            ids.len().max(1)
        } else {
            4
        };
        let mut hovered: Option<(Rect, ProviderSnapshot)> = None;
        for (i, id) in ids.iter().enumerate() {
            let row = i / cols.max(1);
            let col = i % cols.max(1);
            let x = full.left() + cell::PAD + col as f32 * (cell::CELL_W + 8.0);
            let y = full.top() + cell::PAD + row as f32 * (cell::cell_height() + 6.0);
            let rect =
                Rect::from_min_size(Pos2::new(x, y), egui::Vec2::new(cell::CELL_W, cell::cell_height()));
            let snapshot =
                self.bus.snapshot_of(id).unwrap_or_else(|| ProviderSnapshot::new(id));
            let resp = cell::paint_cell(ui, &snapshot, rect, now);
            if resp.hovered() {
                hovered = Some((rect, snapshot));
            }
        }

        // 右键菜单
        drag_area.context_menu(|ui| {
            if ui.button("立即刷新").clicked() {
                self.bus.force_all();
                ui.close();
            }
            ui.separator();
            if ui.button("编辑配置").clicked() {
                let _ = std::fs::create_dir_all(crate::config::data_dir());
                let _ = open::that(config_path());
                ui.close();
            }
            if ui.button("打开数据目录").clicked() {
                crate::store::open_data_dir();
                ui.close();
            }
            ui.separator();
            if ui.button("退出小组件").clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        });

        // 悬停明细卡
        if let Some((rect, snapshot)) = hovered {
            detail::show(&ctx, &snapshot, rect, now);
        }

        // 提示文字
        if !self.config_error.is_empty() {
            painter.text(
                Pos2::new(full.center().x, full.bottom() - 4.0),
                Align2::CENTER_BOTTOM,
                "配置有误：右键 → 编辑配置",
                FontId::proportional(9.0),
                Color32::from_rgb(255, 105, 97),
            );
        } else if ids.is_empty() {
            painter.text(
                Pos2::new(full.center().x, full.center().y),
                Align2::CENTER_CENTER,
                "没有启用的供应商：右键 → 编辑配置",
                FontId::proportional(11.0),
                Color32::from_gray(180),
            );
        }

        // 倒计时每秒走一格
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // 完全透明
    }
}

/// 创建 NativeOptions：透明、无边框、初始位置记忆。
pub fn native_options() -> eframe::NativeOptions {
    let mut viewport = egui::ViewportBuilder::default()
        .with_transparent(true)
        .with_decorations(false)
        .with_app_id("agent-quota-display");
    if let Some(pos) = Position::load() {
        viewport = viewport.with_position([pos.x, pos.y]);
    }
    eframe::NativeOptions { viewport, ..Default::default() }
}

pub fn install_fonts(cc: &eframe::CreationContext<'_>) {
    fonts::install_cjk_font(&cc.egui_ctx);
}
