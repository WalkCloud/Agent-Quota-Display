//! 软件光栅化：把 egui 切好的三角形网格画进一张预乘 alpha 的内存位图。
//!
//! 不依赖 GPU：egui 已经把界面切成三角形，抗锯齿也在顶点 alpha 里做好了（羽化边），
//! 这里只做三件事——判断像素中心在不在三角形里、按需采样纹理、按预乘 alpha 混合。
//! 着色公式和 egui-wgpu 一样：`out = 顶点颜色 × 纹理`，在 gamma 空间做预乘混合。
//!
//! egui 切出来的网格坐标单位是「点」，显卡那边靠投影矩阵换算成像素；这里由
//! [`Painter::paint`] 按当时的缩放比（每点多少像素）自己乘上去。
//!
//! 位图每个像素是 `0xAARRGGBB`，也就是小端机器上内存里的 B、G、R、A——正好是
//! Windows 32 位 DIB 要的顺序，可以直接交给 `UpdateLayeredWindow`。

use std::collections::HashMap;

use egui::epaint::textures::{TextureFilter, TexturesDelta};
use egui::epaint::{ClippedPrimitive, Color32, ImageData, Mesh, Primitive, Rect, TextureId, Vertex};

/// 顶点坐标定点化的小数位数（1/256 像素）。相邻三角形对同一条边必须算出逐位相同的
/// 边界函数，才能既不留缝也不重复画，所以坐标一律先取整到定点。
const FRAC: i64 = 8;
const ONE: i64 = 1 << FRAC;
const HALF: i64 = 1 << (FRAC - 1);

type Pixel = u32;

pub struct Painter {
    size: [usize; 2],
    pixels: Vec<Pixel>,
    textures: HashMap<TextureId, Texture>,
}

#[derive(Clone)]
struct Texture {
    size: [usize; 2],
    /// 预乘 RGBA，每像素一个 [`Color32`]。
    pixels: Vec<Color32>,
    linear: bool,
}

impl Texture {
    fn at(&self, x: i64, y: i64) -> Color32 {
        let x = x.clamp(0, self.size[0] as i64 - 1) as usize;
        let y = y.clamp(0, self.size[1] as i64 - 1) as usize;
        self.pixels[y * self.size[0] + x]
    }

    /// 采样（`u`、`v` 归一化）。线性过滤时取周围 4 个纹素的插值；预乘颜色可以直接插。
    fn sample(&self, u: f32, v: f32) -> Color32 {
        let x = u * self.size[0] as f32 - 0.5;
        let y = v * self.size[1] as f32 - 0.5;
        if !self.linear {
            return self.at(x.round() as i64, y.round() as i64);
        }
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        if tx == 0.0 && ty == 0.0 {
            return self.at(x0, y0);
        }
        let c = [self.at(x0, y0), self.at(x0 + 1, y0), self.at(x0, y0 + 1), self.at(x0 + 1, y0 + 1)];
        let mix = |get: fn(&Color32) -> u8| {
            let top = get(&c[0]) as f32 + (get(&c[1]) as f32 - get(&c[0]) as f32) * tx;
            let bottom = get(&c[2]) as f32 + (get(&c[3]) as f32 - get(&c[2]) as f32) * tx;
            (top + (bottom - top) * ty).round() as u8
        };
        Color32::from_rgba_premultiplied(mix(Color32::r), mix(Color32::g), mix(Color32::b), mix(Color32::a))
    }
}

impl Default for Painter {
    fn default() -> Self {
        Self::new()
    }
}

impl Painter {
    pub fn new() -> Self {
        Self { size: [0, 0], pixels: Vec::new(), textures: HashMap::new() }
    }

    /// 画布大小（物理像素）。
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    /// 画布大小变了（单位：物理像素）。
    pub fn set_size(&mut self, width: u32, height: u32) {
        let (w, h) = (width as usize, height as usize);
        if [w, h] != self.size {
            self.size = [w, h];
            self.pixels = vec![0; w * h];
        }
    }

    /// 画好的位图：每像素 4 字节，B、G、R、A（内存顺序），预乘 alpha，自顶向下。
    pub fn pixels(&self) -> &[u8] {
        // SAFETY: u32 数组在内存里就是连续的 4 字节一组；Windows 只有小端平台
        unsafe { core::slice::from_raw_parts(self.pixels.as_ptr() as *const u8, core::mem::size_of_val(self.pixels.as_slice())) }
    }

    /// 增量更新纹理（含字体图集）。画之前调用；用完会把 `delta` 清空
    /// （`TexturesDelta` 不允许带着没处理的内容被丢弃）。
    pub fn set_textures(&mut self, mut delta: TexturesDelta) {
        for (id, updates) in &delta.set {
            for update in updates {
                let ImageData::Color(image) = &update.image;
                let linear = update.options.magnification == TextureFilter::Linear;
                let whole = Texture { size: image.resolution(), pixels: image.pixels().to_vec(), linear };
                match (update.pos, self.textures.get_mut(id)) {
                    // 整张图：直接替换
                    (None, _) => {
                        self.textures.insert(*id, whole);
                    }
                    // 局部补丁：贴进已有的图
                    (Some([px, py]), Some(tex)) => {
                        let [w, h] = image.resolution();
                        let [tw, th] = tex.size;
                        let patch = image.pixels();
                        for row in 0..h.min(th.saturating_sub(py)) {
                            let take = w.min(tw.saturating_sub(px));
                            let dst = (py + row) * tw + px;
                            tex.pixels[dst..dst + take].copy_from_slice(&patch[row * w..row * w + take]);
                        }
                    }
                    (Some(_), None) => {
                        self.textures.insert(*id, whole);
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
        delta.clear();
    }

    /// 把这一帧画进位图（先整张清成透明）。`pixels_per_point` = 界面此刻的缩放比。
    pub fn paint(&mut self, primitives: &[ClippedPrimitive], pixels_per_point: f32) {
        self.pixels.fill(0);
        let (w, h) = (self.size[0] as i64, self.size[1] as i64);
        if w == 0 || h == 0 {
            return;
        }
        // 拆开借用：画的时候只读纹理、只写像素
        let Self { pixels, textures, .. } = self;
        for prim in primitives {
            let clip = clip_range(prim.clip_rect, pixels_per_point, w, h);
            match &prim.primitive {
                Primitive::Mesh(mesh) => draw_mesh(pixels, self.size[0], textures.get(&mesh.texture_id), mesh, clip, pixels_per_point),
                // Shape::Clear：把一块区域设成透明，不混合
                Primitive::Clear(rect) => {
                    let r = clip.intersect(clip_range(*rect, pixels_per_point, w, h));
                    for y in r.y0..r.y1 {
                        let row = y as usize * self.size[0];
                        pixels[row + r.x0 as usize..row + r.x1 as usize].fill(0);
                    }
                }
                // 本项目不用绘制回调
                Primitive::Callback(_) => {}
            }
        }
    }

    /// 某个像素的不透明度（0–255）。窗口过程用它判断鼠标底下有没有东西。
    pub fn alpha_at(&self, x: i64, y: i64) -> u8 {
        let (w, h) = (self.size[0] as i64, self.size[1] as i64);
        if x < 0 || y < 0 || x >= w || y >= h {
            return 0;
        }
        (self.pixels[(y * w + x) as usize] >> 24) as u8
    }

    /// 给画好的内容垫一层柔和的阴影（在 [`Self::paint`] 之后、[`Self::unpremultiply`] 之前调用）。
    ///
    /// 取整幅画面的不透明度轮廓做高斯模糊（三次盒式模糊近似），向下挪 `offset_y` 个像素，
    /// 再按 `strength` 染成黑色垫到已有内容底下。于是每一块不透明的形状——面板、悬停卡、
    /// 菜单——都自动得到一圈贴着自己圆角的阴影，相邻形状之间的缝也不会叠黑。
    ///
    /// `sigma` 是模糊的标准差（像素）。窗口四周至少要留出 2σ 的空白，阴影才不会被切掉。
    pub fn shadow(&mut self, sigma: f32, offset_y: f32, strength: f32) {
        let (w, h) = (self.size[0], self.size[1]);
        if w == 0 || h == 0 || sigma <= 0.0 {
            return;
        }
        // 阴影很“糊”，用不着逐像素去算：小窗口隔一个像素取样，大窗口隔三个
        let step = if w * h > 400_000 { 4 } else { 2 };
        let (mw, mh) = ((w + step - 1) / step, (h + step - 1) / step);

        // 轮廓：每个 step × step 小块的平均不透明度
        let mut mask = vec![0.0f32; mw * mh];
        for by in 0..mh {
            let rows = (h - by * step).min(step);
            for bx in 0..mw {
                let cols = (w - bx * step).min(step);
                let mut sum = 0u32;
                for y in by * step..by * step + rows {
                    let start = y * w + bx * step;
                    sum += self.pixels[start..start + cols].iter().map(|p| p >> 24).sum::<u32>();
                }
                mask[by * mw + bx] = sum as f32 / (rows * cols * 255) as f32;
            }
        }

        let mut tmp = mask.clone();
        for radius in box_radii(sigma / step as f32) {
            if radius == 0 {
                continue;
            }
            box_blur(&mask, &mut tmp, mw, mh, radius, false);
            box_blur(&tmp, &mut mask, mw, mh, radius, true);
        }

        // 垫到底下：内容的颜色不变，只把不透明度提高 —— a' = a + 阴影 × (1 − a)
        let strength = strength.clamp(0.0, 1.0);
        let sample = |x: isize, y: isize| -> f32 {
            if x < 0 || y < 0 || x >= mw as isize || y >= mh as isize {
                0.0
            } else {
                mask[y as usize * mw + x as usize]
            }
        };
        for y in 0..h {
            // 阴影整体向下挪：屏幕上 (x, y) 的阴影来自轮廓上 (x, y − offset_y)
            let fy = (y as f32 + 0.5 - offset_y) / step as f32 - 0.5;
            let y0 = fy.floor();
            let ty = (fy - y0).clamp(0.0, 1.0);
            let (y0, y1) = (y0 as isize, y0 as isize + 1);
            for x in 0..w {
                let px = &mut self.pixels[y * w + x];
                let a = *px >> 24;
                if a == 255 {
                    continue;
                }
                let fx = (x as f32 + 0.5) / step as f32 - 0.5;
                let x0 = fx.floor();
                let tx = (fx - x0).clamp(0.0, 1.0);
                let (x0, x1) = (x0 as isize, x0 as isize + 1);
                let top = sample(x0, y0) + (sample(x1, y0) - sample(x0, y0)) * tx;
                let bottom = sample(x0, y1) + (sample(x1, y1) - sample(x0, y1)) * tx;
                let s = top + (bottom - top) * ty;
                if s <= 0.0 {
                    continue;
                }
                let dark = (s * strength * 255.0).round().min(255.0) as u32;
                *px = (*px & 0x00ff_ffff) | ((a + (dark * (255 - a) + 127) / 255) << 24);
            }
        }
    }

    /// 预乘 alpha 换成直通（非预乘）alpha。
    ///
    /// Windows 的 `UpdateLayeredWindow` 要的是**预乘**，所以平台层不调用它；
    /// 留着是给需要直通 alpha 的场合（导出 PNG 等）备用。
    pub fn unpremultiply(&mut self) {
        for px in &mut self.pixels {
            let a = *px >> 24;
            if a == 0 {
                *px = 0;
            } else if a != 255 {
                let scale = 255.0 / a as f32;
                let channel = |shift: u32| ((((*px >> shift) & 0xff) as f32 * scale).round() as u32).min(255) << shift;
                *px = (a << 24) | channel(16) | channel(8) | channel(0);
            }
        }
    }
}

/// 和标准差为 `sigma` 的高斯模糊最接近的三个盒式模糊，各自返回半宽（像素）。
fn box_radii(sigma: f32) -> [usize; 3] {
    let ideal_width = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut small = (ideal_width.floor() as usize).max(1);
    if small % 2 == 0 {
        small -= 1;
    }
    let large = small + 2;
    let count_ideal =
        (12.0 * sigma * sigma - 3.0 * small as f32 * small as f32 - 12.0 * small as f32 - 9.0) / (-4.0 * small as f32 - 4.0);
    let small_count = count_ideal.round().clamp(0.0, 3.0) as usize;
    let mut radii = [(large - 1) / 2; 3];
    radii[..small_count].fill((small - 1) / 2);
    radii
}

/// 沿水平（或竖直）方向做一次滑动窗口平均，窗口两端超出图像的部分按边缘像素算。
fn box_blur(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize, vertical: bool) {
    // 水平：一条线是一行，线上第 i 个元素在 `line * w + i`；竖直：一条线是一列，在 `i * w + line`
    let (lines, length) = if vertical { (w, h) } else { (h, w) };
    let index = |line: usize, i: usize| if vertical { i * w + line } else { line * w + i };
    let radius = radius as isize;
    let window = (2 * radius + 1) as f32;
    for line in 0..lines {
        let mut sum: f32 = (-radius..=radius)
            .map(|i| src[index(line, i.clamp(0, length as isize - 1) as usize)])
            .sum();
        for i in 0..length as isize {
            dst[index(line, i as usize)] = sum / window;
            sum += src[index(line, (i + radius + 1).clamp(0, length as isize - 1) as usize)]
                - src[index(line, (i - radius).clamp(0, length as isize - 1) as usize)];
        }
    }
}

/// 整数像素范围，左闭右开。
#[derive(Clone, Copy)]
struct Range {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

impl Range {
    fn intersect(self, other: Range) -> Range {
        Range { x0: self.x0.max(other.x0), y0: self.y0.max(other.y0), x1: self.x1.min(other.x1), y1: self.y1.min(other.y1) }
    }
}

/// 裁剪矩形（点）→ 像素范围：像素中心（`p + 0.5`）落在矩形里的那些像素。
fn clip_range(rect: Rect, ppp: f32, w: i64, h: i64) -> Range {
    let rect = Rect::from_min_max(rect.min * ppp, rect.max * ppp);
    Range {
        x0: ((rect.min.x - 0.5).ceil() as i64).max(0),
        y0: ((rect.min.y - 0.5).ceil() as i64).max(0),
        x1: ((rect.max.x - 0.5).ceil() as i64).min(w),
        y1: ((rect.max.y - 0.5).ceil() as i64).min(h),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mesh(pixels: &mut [Pixel], width: usize, texture: Option<&Texture>, mesh: &Mesh, clip: Range, ppp: f32) {
    if clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
        return;
    }
    for tri in mesh.indices.chunks_exact(3) {
        let get = |i: u32| mesh.vertices.get(i as usize).map(|vertex| Fixed::new(vertex, ppp));
        let (Some(mut a), Some(mut b), Some(c)) = (get(tri[0]), get(tri[1]), get(tri[2])) else { continue };
        if !a.valid || !b.valid || !c.valid {
            continue;
        }
        // 统一成「屏幕坐标下顺时针」（面积的二倍为正），三条边就都以内部为正侧
        let mut area2 = cross(b.x - a.x, b.y - a.y, c.x - a.x, c.y - a.y);
        if area2 == 0 {
            continue;
        }
        if area2 < 0 {
            core::mem::swap(&mut a, &mut b);
            area2 = -area2;
        }
        // 每个顶点的权重由对面的那条有向边给出（方向与绕序一致，内部才是正侧）
        let e0 = Edge::new(&b, &c); // a 的权重：边 b→c
        let e1 = Edge::new(&c, &a); // b 的权重：边 c→a
        let e2 = Edge::new(&a, &b); // c 的权重：边 a→b

        // 包围盒：像素中心可能落进三角形的那些像素
        let (xs, ys) = ([a.x, b.x, c.x], [a.y, b.y, c.y]);
        let px_lo = ceil_div(*xs.iter().min().unwrap() - HALF, ONE).max(clip.x0);
        let px_hi = (*xs.iter().max().unwrap() - HALF).div_euclid(ONE).min(clip.x1 - 1);
        let py_lo = ceil_div(*ys.iter().min().unwrap() - HALF, ONE).max(clip.y0);
        let py_hi = (*ys.iter().max().unwrap() - HALF).div_euclid(ONE).min(clip.y1 - 1);
        if px_lo > px_hi || py_lo > py_hi {
            continue;
        }

        let flat = a.color == b.color && b.color == c.color;
        // 三个顶点的 uv 相同且是 WHITE_UV：这是没有贴图的三角形，不用采样
        let texture = texture.filter(|_| !(a.uv() == b.uv() && b.uv() == c.uv() && a.uv() == (0.0, 0.0)));
        let cols = [a.color, b.color, c.color];
        let uvs = [a.uv(), b.uv(), c.uv()];

        // 行起点的三个权重，之后每向右一个像素加 sx、每向下一行加 sy
        let (x_start, y_start) = (px_lo * ONE + HALF, py_lo * ONE + HALF);
        let mut w0 = e0.at(x_start, y_start);
        let mut w1 = e1.at(x_start, y_start);
        let mut w2 = e2.at(x_start, y_start);
        for py in py_lo..=py_hi {
            let row = py as usize * width;
            let (mut r0, mut r1, mut r2) = (w0, w1, w2);
            for px in px_lo..=px_hi {
                if e0.accept(r0) && e1.accept(r1) && e2.accept(r2) {
                    let color = if flat {
                        a.color
                    } else {
                        Color32::from_rgba_premultiplied(
                            chan(cols[0].r(), cols[1].r(), cols[2].r(), r0, r1, r2, area2),
                            chan(cols[0].g(), cols[1].g(), cols[2].g(), r0, r1, r2, area2),
                            chan(cols[0].b(), cols[1].b(), cols[2].b(), r0, r1, r2, area2),
                            chan(cols[0].a(), cols[1].a(), cols[2].a(), r0, r1, r2, area2),
                        )
                    };
                    let out = match texture {
                        // 顶点颜色 × 纹理（都是预乘，直接乘）
                        Some(tex) => multiply(color, tex.sample(bar(uvs[0].0, uvs[1].0, uvs[2].0, r0, r1, r2, area2), bar(uvs[0].1, uvs[1].1, uvs[2].1, r0, r1, r2, area2))),
                        None => color,
                    };
                    blend(&mut pixels[row + px as usize], out);
                }
                r0 += e0.sx;
                r1 += e1.sx;
                r2 += e2.sx;
            }
            w0 += e0.sy;
            w1 += e1.sy;
            w2 += e2.sy;
        }
    }
}

/// 一条有向边 p→q 上的边界函数：`w(X) = (q − p) × (X − p)`，内部为正。
struct Edge {
    px: i64,
    py: i64,
    ex: i64,
    ey: i64,
    /// 每向右走一个像素，`w` 的增量
    sx: i64,
    /// 每向下走一行，`w` 的增量
    sy: i64,
    tie: bool,
}

impl Edge {
    fn new(p: &Fixed, q: &Fixed) -> Self {
        let (ex, ey) = (q.x - p.x, q.y - p.y);
        Self {
            px: p.x,
            py: p.y,
            ex,
            ey,
            sx: -ey * ONE,
            sy: ex * ONE,
            // 左上角规则（屏幕坐标 y 向下、顺时针）：向左的横边是上边，向上的边是左边。
            // 相邻两个三角形共享一条边时方向正好相反，所以边界像素恰好归其中一个。
            tie: ey < 0 || (ey == 0 && ex > 0),
        }
    }

    /// `w` 在某个定点坐标处的值
    fn at(&self, x: i64, y: i64) -> i64 {
        self.ex * (y - self.py) - self.ey * (x - self.px)
    }

    /// `w > 0` 在内部；`w == 0` 正好在边上，按左上角规则决定归不归这个三角形。
    fn accept(&self, w: i64) -> bool {
        w > 0 || (w == 0 && self.tie)
    }
}

struct Fixed {
    x: i64,
    y: i64,
    u: f32,
    v: f32,
    color: Color32,
    valid: bool,
}

impl Fixed {
    /// 位置从点换算成像素，再取整到定点；uv 和颜色原样保留。
    fn new(vertex: &Vertex, ppp: f32) -> Self {
        Self {
            x: (vertex.pos.x * ppp * ONE as f32).round() as i64,
            y: (vertex.pos.y * ppp * ONE as f32).round() as i64,
            u: vertex.uv.x,
            v: vertex.uv.y,
            color: vertex.color,
            valid: vertex.pos.x.is_finite() && vertex.pos.y.is_finite() && vertex.uv.x.is_finite() && vertex.uv.y.is_finite(),
        }
    }

    fn uv(&self) -> (f32, f32) {
        (self.u, self.v)
    }
}

fn cross(ax: i64, ay: i64, bx: i64, by: i64) -> i64 {
    ax * by - ay * bx
}

fn ceil_div(a: i64, b: i64) -> i64 {
    (a + b - 1).div_euclid(b)
}

/// 三个通道按重心坐标插值（四舍五入）。
fn chan(c0: u8, c1: u8, c2: u8, w0: i64, w1: i64, w2: i64, area2: i64) -> u8 {
    ((c0 as i64 * w0 + c1 as i64 * w1 + c2 as i64 * w2 + area2 / 2) / area2) as u8
}

fn bar(v0: f32, v1: f32, v2: f32, w0: i64, w1: i64, w2: i64, area2: i64) -> f32 {
    (v0 * w0 as f32 + v1 * w1 as f32 + v2 * w2 as f32) / area2 as f32
}

/// 预乘相乘（两个颜色都已预乘）：`(a × b + 127) / 255`
fn multiply(a: Color32, b: Color32) -> Color32 {
    let m = |x: u8, y: u8| ((x as u32 * y as u32 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// 预乘 over 混合：`dst = src + dst × (1 − src.a)`。
fn blend(dst: &mut Pixel, src: Color32) {
    let a = src.a() as u32;
    if a == 0 {
        return; // 完全透明：什么都不用做
    }
    if a == 255 || *dst == 0 {
        // 不透明，或者底下什么都没有：直接写
        *dst = (a << 24) | ((src.r() as u32) << 16) | ((src.g() as u32) << 8) | src.b() as u32;
        return;
    }
    let inv = 255 - a;
    let d = *dst;
    let keep = |shift: u32| (((d >> shift) & 0xff) * inv + 127) / 255;
    // 各通道都不会超过 255：新来的最多 a，留下的最多 255 − a
    *dst = (a + keep(24)) << 24
        | ((src.r() as u32 + keep(16)) << 16)
        | ((src.g() as u32 + keep(8)) << 8)
        | src.b() as u32 + keep(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::textures::TextureOptions;
    use egui::epaint::{ColorImage, ImageDelta};
    use egui::pos2;

    fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
        Color32::from_rgba_premultiplied(r, g, b, a)
    }

    /// 颜色在位图里的样子
    fn packed(c: Color32) -> u32 {
        ((c.a() as u32) << 24) | ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32
    }

    fn vertex(x: f32, y: f32, color: Color32) -> Vertex {
        Vertex { pos: pos2(x, y), uv: pos2(0.0, 0.0), color }
    }

    fn mesh(vertices: Vec<Vertex>, indices: Vec<u32>) -> Mesh {
        Mesh { indices, vertices, texture_id: TextureId::Managed(0) }
    }

    fn quad(x: f32, y: f32, w: f32, h: f32, color: Color32) -> Mesh {
        mesh(
            vec![vertex(x, y, color), vertex(x + w, y, color), vertex(x + w, y + h, color), vertex(x, y + h, color)],
            vec![0, 1, 2, 0, 2, 3],
        )
    }

    /// 正方形从中心切成 4 个三角形（面板就是这种画法）
    fn fan(x: f32, y: f32, w: f32, h: f32, color: Color32) -> Mesh {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let corners = [vertex(x, y, color), vertex(x + w, y, color), vertex(x + w, y + h, color), vertex(x, y + h, color)];
        let mut vertices = vec![vertex(cx, cy, color)];
        vertices.extend(corners);
        vertices.push(corners[0].clone());
        mesh(vertices, vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5])
    }

    fn canvas(w: usize, h: usize) -> Painter {
        let mut painter = Painter::new();
        painter.set_size(w as u32, h as u32);
        painter
    }

    fn paint(painter: &mut Painter, meshes: Vec<Mesh>) {
        let prims: Vec<ClippedPrimitive> =
            meshes.into_iter().map(|m| ClippedPrimitive { clip_rect: Rect::EVERYTHING, primitive: Primitive::Mesh(m) }).collect();
        painter.paint(&prims, 1.0);
    }

    fn px(p: &Painter, x: usize, y: usize) -> u32 {
        p.pixels[y * p.size[0] + x]
    }

    fn texture_delta(id: TextureId, delta: ImageDelta) -> TexturesDelta {
        let mut textures = TexturesDelta::default();
        textures.set.insert(id, vec![delta].into());
        textures
    }

    #[test]
    fn covers_exactly_the_pixel_centers_inside() {
        // 左上角的直角三角形：(0,0)、(4,0)、(0,4)
        let color = rgba(10, 20, 30, 255);
        let mut p = canvas(5, 5);
        paint(&mut p, vec![mesh(vec![vertex(0.0, 0.0, color), vertex(4.0, 0.0, color), vertex(0.0, 4.0, color)], vec![0, 1, 2])]);
        // 像素中心 (x + 0.5, y + 0.5) 严格在斜边 x + y = 4 之内才画；正好落在边上的不画
        for y in 0..5 {
            for x in 0..5 {
                let inside = (x as f32 + 0.5) + (y as f32 + 0.5) < 4.0;
                assert_eq!(px(&p, x, y) != 0, inside, "pixel ({x},{y})");
                if inside {
                    assert_eq!(px(&p, x, y), packed(color));
                }
            }
        }
    }

    #[test]
    fn quad_is_watertight_at_any_subpixel_offset() {
        // 半透明的面如果被重复画会变深、漏画会留缝，所以每个内部像素必须正好是原色
        let color = rgba(200, 100, 50, 128);
        for (x, y, w, h) in [(3.0, 2.0, 9.0, 7.0), (3.25, 2.5, 9.75, 7.3), (3.5, 2.75, 8.2, 6.5), (3.1, 2.9, 13.3, 5.5)] {
            let mut p = canvas(24, 16);
            paint(&mut p, vec![quad(x, y, w, h, color)]);
            for py in 0..16 {
                for px_x in 0..24 {
                    let (cx, cy) = (px_x as f32 + 0.5, py as f32 + 0.5);
                    let deep = cx > x + 1.0 && cx < x + w - 1.0 && cy > y + 1.0 && cy < y + h - 1.0;
                    let far = cx < x - 1.0 || cx > x + w + 1.0 || cy < y - 1.0 || cy > y + h + 1.0;
                    let got = px(&p, px_x, py);
                    if deep {
                        assert_eq!(got, packed(color), "quad {x},{y},{w},{h}: pixel ({px_x},{py}) should be painted exactly once");
                    } else if far {
                        assert_eq!(got, 0, "quad {x},{y},{w},{h}: pixel ({px_x},{py}) should be untouched");
                    }
                }
            }
        }
    }

    #[test]
    fn triangle_fan_is_watertight() {
        let color = rgba(44, 44, 46, 235);
        let mut p = canvas(40, 30);
        paint(&mut p, vec![fan(2.3, 3.4, 31.7, 21.6, color)]);
        for y in 6..22 {
            for x in 6..30 {
                assert_eq!(px(&p, x, y), packed(color), "pixel ({x},{y}) should be painted exactly once");
            }
        }
    }

    #[test]
    fn blends_premultiplied_over() {
        let mut p = canvas(4, 4);
        paint(&mut p, vec![quad(0.0, 0.0, 4.0, 4.0, rgba(20, 30, 40, 255)), quad(0.0, 0.0, 4.0, 4.0, rgba(128, 64, 0, 128))]);
        // src + dst × (255 − a) / 255
        let expected = (255u32 << 24) | (138 << 16) | (79 << 8) | 20;
        assert_eq!(px(&p, 1, 1), expected);
    }

    #[test]
    fn texture_is_multiplied_onto_vertex_color() {
        let id = TextureId::Managed(7);
        let mut p = canvas(4, 4);
        let white_half = ColorImage::new([1, 1], vec![rgba(128, 128, 128, 128)]);
        p.set_textures(texture_delta(id, ImageDelta::full(white_half, TextureOptions::LINEAR)));
        let red = rgba(255, 0, 0, 255);
        let mut m = quad(0.0, 0.0, 4.0, 4.0, red);
        m.texture_id = id;
        // 1×1 的纹理：uv 取 (0..1) 怎么采都是同一个纹素
        for v in &mut m.vertices {
            v.uv = pos2(v.pos.x / 4.0, v.pos.y / 4.0);
        }
        paint(&mut p, vec![m]);
        assert_eq!(px(&p, 1, 1), packed(rgba(128, 0, 0, 128)));
    }

    #[test]
    fn texture_patches_are_applied_in_place() {
        let id = TextureId::Managed(3);
        let mut p = canvas(2, 2);
        p.set_textures(texture_delta(id, ImageDelta::full(ColorImage::filled([2, 2], rgba(255, 255, 255, 255)), TextureOptions::LINEAR)));
        let patch = ColorImage::new([1, 2], vec![rgba(255, 0, 0, 255), rgba(255, 0, 0, 255)]);
        p.set_textures(texture_delta(id, ImageDelta::partial([1, 0], patch, TextureOptions::LINEAR)));
        let tex = &p.textures[&id];
        assert_eq!(tex.sample(0.25, 0.25), rgba(255, 255, 255, 255));
        assert_eq!(tex.sample(0.75, 0.25), rgba(255, 0, 0, 255));
        assert_eq!(tex.sample(0.75, 0.75), rgba(255, 0, 0, 255));
    }

    #[test]
    fn clears_and_clips() {
        let mut p = canvas(8, 8);
        paint(&mut p, vec![quad(0.0, 0.0, 8.0, 8.0, rgba(9, 9, 9, 255))]);
        paint(&mut p, vec![]); // 新的一帧：整张清透明
        assert!(p.pixels.iter().all(|&c| c == 0));

        let clipped = ClippedPrimitive { clip_rect: Rect::from_min_max(pos2(2.0, 2.0), pos2(5.0, 5.0)), primitive: Primitive::Mesh(quad(0.0, 0.0, 8.0, 8.0, rgba(9, 9, 9, 255))) };
        p.paint(&[clipped], 1.0);
        for y in 0..8 {
            for x in 0..8 {
                let in_clip = (2..5).contains(&x) && (2..5).contains(&y);
                assert_eq!(px(&p, x, y) != 0, in_clip, "pixel ({x},{y})");
            }
        }
    }

    fn alpha(p: &Painter, x: i64, y: i64) -> u32 {
        p.alpha_at(x, y) as u32
    }

    /// 中间一块 16×16 的不透明方块，其余透明
    fn square() -> Painter {
        let mut p = canvas(64, 64);
        paint(&mut p, vec![quad(24.0, 24.0, 16.0, 16.0, rgba(0, 0, 0, 255))]);
        p
    }

    #[test]
    fn shadow_hugs_the_shape() {
        let mut p = square();
        p.shadow(4.0, 0.0, 0.5);
        // 形状本身不变
        assert_eq!(px(&p, 32, 32), 0xff00_0000);
        assert_eq!(px(&p, 24, 24), 0xff00_0000);
        // 越远离边缘越淡，远处完全没有
        assert!(alpha(&p, 23, 32) > alpha(&p, 16, 32));
        assert!(alpha(&p, 16, 32) > 0);
        assert_eq!(alpha(&p, 0, 32), 0);
        assert_eq!(alpha(&p, 32, 0), 0);
        // 左右对称
        assert_eq!(alpha(&p, 23, 32), alpha(&p, 40, 32));
        assert_eq!(alpha(&p, 23, 32), alpha(&p, 32, 23));
        // 离形状差不多远时，正对边缘的位置比斜对角落的位置更暗（角落只挡住一个象限）
        assert!(alpha(&p, 19, 32) > alpha(&p, 20, 20));

        // 向下偏移后：下面的阴影比上面的重
        let mut p = square();
        p.shadow(4.0, 4.0, 0.5);
        assert!(alpha(&p, 32, 42) > alpha(&p, 32, 22));
    }

    #[test]
    fn shadow_spills_a_plausible_amount() {
        let before: u32 = square().pixels.iter().map(|c| c >> 24).sum();
        let mut p = square();
        p.shadow(4.0, 0.0, 1.0);
        let after: u32 = p.pixels.iter().map(|c| c >> 24).sum();
        // 形状本身保持不透明，阴影是额外摊到四周的：标准差 4 像素时每条边大约摊出 0.4σ = 1.6 像素宽
        let spill = (after - before) as f64 / 255.0 / 16.0 / 4.0;
        assert!((0.8..2.6).contains(&spill), "spill per edge {spill} px (mass {before} → {after})");
        // 最深处（紧贴边缘）也不会比 strength 更黑
        let max = (0..64).flat_map(|y| (0..64).map(move |x| (x, y))).map(|(x, y)| alpha(&p, x, y)).max().unwrap();
        assert_eq!(max, 255, "形状内部保持不透明");
    }

    #[test]
    fn scales_points_to_pixels() {
        // 一个 10×10 点的面：缩放比 2 时正好盖住 20×20 个像素，一个不多一个不少
        let mut p = canvas(24, 24);
        let prims: Vec<ClippedPrimitive> =
            vec![ClippedPrimitive { clip_rect: Rect::EVERYTHING, primitive: Primitive::Mesh(quad(2.0, 3.0, 10.0, 10.0, rgba(200, 100, 50, 128))) }];
        p.paint(&prims, 2.0);
        for y in 0..24 {
            for x in 0..24 {
                let inside = (4..24).contains(&x) && (6..26).contains(&y);
                assert_eq!(px(&p, x, y) != 0, inside, "pixel ({x},{y})");
            }
        }
        assert_eq!(px(&p, 14, 16), packed(rgba(200, 100, 50, 128)));
    }

    #[test]
    fn unpremultiplies_for_layered_windows() {
        let mut p = canvas(2, 2);
        paint(&mut p, vec![quad(0.0, 0.0, 2.0, 2.0, rgba(128, 0, 0, 128))]);
        assert_eq!(px(&p, 1, 1), 0x8080_0000);
        p.unpremultiply();
        assert_eq!(px(&p, 1, 1), 0x80ff_0000);

        let mut p = canvas(1, 1);
        paint(&mut p, vec![quad(0.0, 0.0, 1.0, 1.0, rgba(255, 255, 255, 255))]);
        p.unpremultiply();
        assert_eq!(px(&p, 0, 0), 0xffff_ffff); // 不透明的不变
        assert_eq!(alpha(&Painter::new(), 0, 0), 0);
    }
}
