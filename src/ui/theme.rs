//! 视觉基调：颜色工具、面板底、圆弧等共享的自绘图形。
//!
//! 所有尺寸单位都是「点」（pt）：egui 按当前屏幕的缩放比把它们换算成物理像素，
//! 所以 1080p、Retina、4K 上看起来大小一致。自绘的图形边缘都带一圈「1 物理像素」宽的
//! 羽化过渡，不依赖 MSAA，也不依赖高分屏，在任何屏幕上轮廓都是平滑的。

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// 剩余 ≤ 20% 算告急。
pub const LOW: f64 = crate::model::LOW_REMAINING_PCT;

/// 白天 / 黑夜主题。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Dark,
    Light,
}

static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_mode(m: Mode) {
    MODE.store(matches!(m, Mode::Light) as u8, std::sync::atomic::Ordering::Relaxed);
}

pub fn mode() -> Mode {
    if MODE.load(std::sync::atomic::Ordering::Relaxed) == 1 { Mode::Light } else { Mode::Dark }
}

/// 按当地小时自动切换：6:00–18:00 白天，其余黑夜。
pub fn mode_for_hour(hour: u32) -> Mode {
    if (6..18).contains(&hour) { Mode::Light } else { Mode::Dark }
}

/// 中性色（文字 / 轨道 / 描边）：黑夜用白、白天用黑，随主题翻转。
pub fn ink(a: f32) -> Color32 {
    match mode() {
        Mode::Dark => white(a),
        Mode::Light => rgba(0, 0, 0, a),
    }
}

/// 面板 / 卡片底的上下渐变色。
fn surface() -> (Color32, Color32) {
    match mode() {
        Mode::Dark => (rgba(44, 44, 46, 0.92), rgba(28, 28, 30, 0.95)),
        Mode::Light => (rgba(255, 255, 255, 0.92), rgba(242, 242, 247, 0.95)),
    }
}

/// 轨道 / 进度条底：Apple systemFill 灰，浅深两模式都协调。
pub fn fill_track() -> Color32 {
    rgba(120, 120, 128, if matches!(mode(), Mode::Dark) { 0.28 } else { 0.20 })
}

/// 角标外圈（把角标和弧隔开的底色）。
pub fn badge_ring() -> Color32 {
    match mode() {
        Mode::Dark => rgba(22, 22, 26, 0.96),
        Mode::Light => rgba(255, 255, 255, 0.96),
    }
}

/// 错误提示块底色。
pub fn error_bg() -> Color32 {
    rgba(255, 69, 59, if matches!(mode(), Mode::Dark) { 0.10 } else { 0.12 })
}

/// 档位小胶囊底色（品牌色淡化）。
pub fn pill_bg(brand: Color32) -> Color32 {
    rgba(brand.r(), brand.g(), brand.b(), if matches!(mode(), Mode::Dark) { 0.16 } else { 0.14 })
}

/// 右键菜单底。
pub fn menu_fill() -> Color32 {
    match mode() {
        Mode::Dark => rgba(32, 32, 38, 0.97),
        Mode::Light => rgba(255, 255, 255, 0.98),
    }
}
pub const LOW_RED: Color32 = Color32::from_rgb(255, 59, 48); // Apple systemRed
/// 上次查询失败、显示的是旧数据。
pub const WARN: Color32 = Color32::from_rgb(255, 159, 10); // Apple systemOrange

/// 画笔 + 当前缩放比（每点多少物理像素）。
#[derive(Clone)]
pub struct Pen {
    pub painter: Painter,
    ppp: f32,
    /// 整体不透明度（淡入淡出用），所有经由此画笔画的东西都会乘上它。
    alpha: f32,
}

impl Pen {
    pub fn new(painter: Painter, pixels_per_point: f32) -> Self {
        Self {
            painter,
            ppp: if pixels_per_point.is_finite() { pixels_per_point.max(0.25) } else { 1.0 },
            alpha: 1.0,
        }
    }

    /// 同一支画笔，但整体按 `alpha` 变淡。
    pub fn faded(&self, alpha: f32) -> Self {
        Self { painter: self.painter.clone(), ppp: self.ppp, alpha: self.alpha * alpha.clamp(0.0, 1.0) }
    }

    /// 整体不透明度。
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// 一个物理像素等于多少点。
    pub fn px(&self) -> f32 {
        1.0 / self.ppp
    }

    pub fn text(&self, pos: Pos2, align: Align2, text: impl ToString, font: FontId, color: Color32) {
        self.painter.text(pos, align, text, font, fade(color, self.alpha));
    }

    /// 文字宽度（点）。
    pub fn text_width(&self, text: &str, font: FontId) -> f32 {
        self.painter.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER).size().x
    }

    /// 换好行的文字块（超宽自动折行），用于长错误信息。
    pub fn layout(&self, text: &str, font: FontId, color: Color32, wrap_width: f32) -> Arc<egui::Galley> {
        self.painter.layout(text.to_owned(), font, fade(color, self.alpha), wrap_width)
    }

    pub fn circle(&self, center: Pos2, radius: f32, color: Color32) {
        self.painter.circle_filled(center, radius, fade(color, self.alpha));
    }

    pub fn circle_stroked(&self, center: Pos2, radius: f32, fill: Color32, stroke: Stroke) {
        let k = self.alpha;
        self.painter.circle_stroke(center, radius, Stroke::new(stroke.width, fade(stroke.color, k)));
        self.painter.circle_filled(center, radius, fade(fill, k));
    }

    /// 纯色圆角矩形（egui 自带羽化边缘）。
    pub fn rounded(&self, rect: Rect, radius: f32, color: Color32) {
        self.painter.rect_filled(rect, radius, fade(color, self.alpha));
    }

    /// 沿任意折线描边（egui 自带羽化边缘）。
    pub fn polyline(&self, points: Vec<Pos2>, stroke: Stroke, closed: bool) {
        let stroke = Stroke::new(stroke.width, fade(stroke.color, self.alpha));
        self.painter.add(if closed { Shape::closed_line(points, stroke) } else { Shape::line(points, stroke) });
    }
}

// ───────────────────────── 颜色 ─────────────────────────

/// 带透明度的白色（`a` ∈ 0..1）。
pub fn white(a: f32) -> Color32 {
    rgba(255, 255, 255, a)
}

/// 带透明度的颜色（`a` ∈ 0..1）。
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied((r as f32 * a) as u8, (g as f32 * a) as u8, (b as f32 * a) as u8, (255.0 * a) as u8)
}

/// 整体变淡：把颜色（含透明度）乘上 `k`。
pub fn fade(color: Color32, k: f32) -> Color32 {
    color.linear_multiply(k.clamp(0.0, 1.0))
}

/// 两个颜色之间插值（`t` ∈ 0..1）。
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()), lerp(a.a(), b.a()))
}

fn vertex(pos: Pos2, color: Color32) -> egui::epaint::Vertex {
    egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color }
}

fn emit(mesh: &mut egui::Mesh, pos: Pos2, color: Color32) -> u32 {
    let index = mesh.vertices.len() as u32;
    mesh.vertices.push(vertex(pos, color));
    index
}

// ───────────────────────── 面板 / 卡片的底 ─────────────────────────

/// 圆角矩形轮廓上的点及其外法线，从右上角起顺时针绕一圈。
fn rounded_outline(rect: Rect, radius: f32, steps: usize) -> Vec<(Pos2, Vec2)> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        Pos2::new(rect.right() - r, rect.top() + r),
        Pos2::new(rect.right() - r, rect.bottom() - r),
        Pos2::new(rect.left() + r, rect.bottom() - r),
        Pos2::new(rect.left() + r, rect.top() + r),
    ];
    let mut out = Vec::with_capacity(corners.len() * steps);
    for (k, center) in corners.iter().enumerate() {
        let start = 270.0 + 90.0 * k as f32;
        for i in 0..steps {
            let a = (start + 90.0 * i as f32 / steps as f32).to_radians();
            let normal = Vec2::new(a.cos(), a.sin());
            out.push((*center + normal * r, normal));
        }
    }
    out
}

/// 上浅下深的渐变圆角矩形，外圈带羽化边。
pub fn rounded_gradient(pen: &Pen, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    let outline = rounded_outline(rect, radius, 12);
    let n = outline.len();
    if n < 3 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let at = |p: Pos2| mix(top, bottom, ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0));
    let mut mesh = egui::Mesh::default();

    // 内部：从中心向轮廓做扇形，顶点颜色只随高度变化，所以插值出来正好是竖直渐变
    let center = emit(&mut mesh, rect.center(), at(rect.center()));
    for (p, _) in &outline {
        emit(&mut mesh, *p, at(*p));
    }
    for i in 0..n {
        mesh.add_triangle(center, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }

    // 外圈：从轮廓向外 1 物理像素，渐变到全透明
    let fringe = mesh.vertices.len() as u32;
    for (p, normal) in &outline {
        emit(&mut mesh, *p, at(*p));
        emit(&mut mesh, *p + *normal * pen.px(), Color32::TRANSPARENT);
    }
    for i in 0..n {
        let a = fringe + (i * 2) as u32;
        let b = fringe + (((i + 1) % n) * 2) as u32;
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b + 1, b);
    }
    pen.painter.add(Shape::Mesh(Arc::new(mesh)));
}

/// 横向渐变的圆角进度条填充（左深右亮）。
pub fn bar_gradient(pen: &Pen, rect: Rect, radius: f32, from: Color32, to: Color32) {
    let (from, to) = (fade(from, pen.alpha()), fade(to, pen.alpha()));
    if rect.width() < 0.5 || rect.height() <= 0.0 {
        return;
    }
    let outline = rounded_outline(rect, radius, 8);
    let n = outline.len();
    let at = |p: Pos2| mix(from, to, ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    let mut mesh = egui::Mesh::default();
    let center = emit(&mut mesh, rect.center(), at(rect.center()));
    for (p, _) in &outline {
        emit(&mut mesh, *p, at(*p));
    }
    for i in 0..n {
        mesh.add_triangle(center, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    let fringe = mesh.vertices.len() as u32;
    for (p, normal) in &outline {
        emit(&mut mesh, *p, at(*p));
        emit(&mut mesh, *p + *normal * pen.px(), Color32::TRANSPARENT);
    }
    for i in 0..n {
        let a = fringe + (i * 2) as u32;
        let b = fringe + (((i + 1) % n) * 2) as u32;
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b + 1, b);
    }
    pen.painter.add(Shape::Mesh(Arc::new(mesh)));
}

/// 面板 / 卡片的底：上浅下深的渐变、发丝描边、顶边一道高光。
/// 用变淡后的画笔来画，整块面板就会跟着淡入淡出。
pub fn panel(pen: &Pen, rect: Rect, radius: f32) {
    let alpha = pen.alpha();
    let (top_c, bottom_c) = surface();
    rounded_gradient(pen, rect, radius, fade(top_c, alpha), fade(bottom_c, alpha));

    let outline = rounded_outline(rect, radius, 12);
    let points: Vec<Pos2> = outline.iter().map(|(p, _)| *p).collect();
    let hairline = 0.75f32.max(pen.px());
    pen.polyline(points.clone(), Stroke::new(hairline, ink(if matches!(mode(), Mode::Dark) { 0.10 } else { 0.07 })), true);

    // 顶边高光：左上圆角的后半段 → 上边 → 右上圆角的前半段
    let quarter = outline.len() / 4;
    let half = quarter / 2;
    let mut top: Vec<Pos2> = points[quarter * 3 + half..].to_vec();
    top.extend_from_slice(&points[..half + 1]);
    let highlight = if matches!(mode(), Mode::Dark) { white(0.14) } else { white(0.65) };
    pen.polyline(top, Stroke::new(hairline, highlight), false);
}

// ───────────────────────── 圆弧 ─────────────────────────

/// 环上的一段带子：圆心 `center`，中线半径 `radius`，线宽 `width`，从 `start_deg` 顺时针画到
/// `end_deg`（屏幕坐标 y 向下：0° 在右，90° 在下，-90° 在正上），两端圆头，
/// 颜色沿线从 `c0` 渐变到 `c1`。角度范围之外（包括两段弧之间的间隙）不会被碰到。
#[allow(clippy::too_many_arguments)]
pub fn arc_band(
    pen: &Pen,
    center: Pos2,
    radius: f32,
    width: f32,
    start_deg: f32,
    end_deg: f32,
    c0: Color32,
    c1: Color32,
) {
    let span = end_deg - start_deg;
    if span <= 0.05 || width <= 0.0 || radius <= 0.0 {
        return;
    }
    let aa = pen.px();
    let h = width / 2.0;
    let steps = ((span / 3.0).ceil() as usize).clamp(2, 160);
    let cap_steps = 12usize;
    let rad = |deg: f32| deg.to_radians();
    let dir = |deg: f32| Vec2::new(rad(deg).cos(), rad(deg).sin());

    // 闭合轮廓：外侧弧 → 末端圆头 → 内侧弧 → 起端圆头。每个点带外法线和颜色。
    let mut outline: Vec<(Pos2, Vec2, Color32)> = Vec::new();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let n = dir(start_deg + span * t);
        outline.push((center + n * (radius + h), n, mix(c0, c1, t)));
    }
    let end_center = center + dir(end_deg) * radius;
    for i in 1..cap_steps {
        let n = dir(end_deg + 180.0 * i as f32 / cap_steps as f32);
        outline.push((end_center + n * h, n, c1));
    }
    for i in (0..=steps).rev() {
        let t = i as f32 / steps as f32;
        let n = -dir(start_deg + span * t);
        outline.push((center - n * (radius - h), n, mix(c0, c1, t)));
    }
    let start_center = center + dir(start_deg) * radius;
    for i in 1..cap_steps {
        let n = dir(start_deg + 180.0 + 180.0 * i as f32 / cap_steps as f32);
        outline.push((start_center + n * h, n, c0));
    }

    let at = |k: usize| outline[k % outline.len()].0;
    let inner = |i: usize| (steps + 1) + (cap_steps - 1) + (steps - i);
    let end_outer = steps;          // 外侧弧的末端 = 末端圆头的起点
    let end_inner = end_outer + cap_steps; // 内侧弧的末端 = 末端圆头的终点
    let start_inner = inner(0);     // 内侧弧的起端 = 起端圆头的起点
    let last = outline.len();       // 绕回外侧弧的起端

    let mut mesh = egui::Mesh::default();
    // 弧身：外、内两侧之间的四边形
    for i in 0..steps {
        let (o0, o1) = (at(i), at(i + 1));
        let (n0, n1) = (at(inner(i)), at(inner(i + 1)));
        let a = emit(&mut mesh, o0, outline[i].2);
        let b = emit(&mut mesh, o1, outline[i + 1].2);
        let c = emit(&mut mesh, n0, outline[inner(i)].2);
        let d = emit(&mut mesh, n1, outline[inner(i + 1)].2);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
    // 两端圆头：半圆扇面
    for (pivot, from, to) in [(end_center, end_outer, end_inner), (start_center, start_inner, last)] {
        let p = emit(&mut mesh, pivot, outline[from].2);
        for k in from..to {
            let a = emit(&mut mesh, at(k), outline[k].2);
            let b = emit(&mut mesh, at(k + 1), outline[(k + 1) % outline.len()].2);
            mesh.add_triangle(p, a, b);
        }
    }
    // 外圈羽化：整个闭合轮廓向外 1 物理像素，渐变到全透明
    let count = outline.len();
    for k in 0..count {
        let j = (k + 1) % count;
        let a = emit(&mut mesh, outline[k].0, outline[k].2);
        let b = emit(&mut mesh, outline[j].0, outline[j].2);
        let c = emit(&mut mesh, outline[k].0 + outline[k].1 * aa, Color32::TRANSPARENT);
        let d = emit(&mut mesh, outline[j].0 + outline[j].1 * aa, Color32::TRANSPARENT);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
    pen.painter.add(Shape::Mesh(Arc::new(mesh)));
}
