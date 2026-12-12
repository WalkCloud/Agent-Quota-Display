//! Windows：自己建窗口、自己跑消息循环，界面由软件光栅化（[`crate::render`]）画进分层窗口。
//!
//! 为什么不走 eframe：通用的桌面小组件不该依赖显卡——很多笔记本只有核显，各家驱动的
//! 透明窗口行为也不一样。这里只用到 Windows 自带的分层窗口（`WS_EX_LAYERED` +
//! `UpdateLayeredWindow`），逐像素透明由系统合成器保证，有没有独显、是哪家的显卡都一个样。
//!
//! 怎么做到“像桌面的一部分”：
//! - 窗口挂在桌面图标所在的那个窗口（Progman）底下：天然在所有窗口之下，不进 Alt+Tab
//!   和任务栏，Win+D“显示桌面”也不影响。explorer 重启时桌面窗口会重建，所以有个看门狗
//!   定时器负责把窗口重新挂上去；实在找不到桌面窗口，就退回“顶层窗口压到最底层”。
//! - 不抢焦点：`WS_EX_NOACTIVATE`，并且 `WM_MOUSEACTIVATE` 回 `MA_NOACTIVATE`，
//!   怎么点都不会把用户正在用的窗口顶掉，桌面也不会被“点成活动窗口”。
//! - 只在画了东西的地方接收鼠标：`WM_NCHITTEST` 查位图，鼠标底下的像素不够不透明
//!   （阴影、透明边距）就把点击放行给后面的桌面图标。
//!
//! 仅支持 64 位构建（GetWindowLongPtrW 在 windows-sys 里按 pointer64 导出）。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::epaint::Vec2;
use egui::{
    Context, CursorIcon, Event, FullOutput, PointerButton, Pos2, RawInput, Rect, ViewportCommand, ViewportId, ViewportIdMap,
    ViewportInfo,
};
use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW,
    MonitorFromPoint, MonitorFromWindow, ScreenToClient, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HBITMAP, HGDIOBJ, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetWindowDpiAwarenessContext, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GetClientRect,
    GetMessageW, GetParent, GetWindow, GetWindowLongPtrW, GetWindowRect, GW_HWNDNEXT, HCURSOR, HTCLIENT, HTTRANSPARENT,
    HWND_BOTTOM, HWND_TOP,
    IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZENS, IDC_SIZEWE, KillTimer, LoadCursorW, MA_NOACTIVATE, MB_ICONERROR, MB_OK,
    MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW, MSG, CREATESTRUCTW,
    GWLP_USERDATA, GWL_STYLE, PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetParent, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOACTIVATE,
    SW_SHOWNOACTIVATE, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CAPTURECHANGED, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCCREATE, WM_NCHITTEST, WM_NCDESTROY,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::config::Config;
use crate::fetch::Bus;
use crate::render::Painter;
use crate::ui::app::{self, App, ConfigError, Preview, SHADOW_DROP, SHADOW_SIGMA};
use crate::ui::cell;

const CLASS_NAME: PCWSTR = w!("AgentQuotaDisplay.Widget");
/// 鼠标离开窗口（windows-sys 把它放到了另一个 feature 里，自己声明一下省得多拉一个模块）。
const WM_MOUSELEAVE: u32 = 0x02A3;
/// 重画定时器（挂在窗口上）和看门狗定时器（挂在线程上，窗口没了也照跑）。
const TIMER_REPAINT: usize = 1;
const TIMER_WATCHDOG: usize = 2;
const WATCHDOG_INTERVAL_MS: u32 = 2000;
/// 自己给自己投递的“马上重画”消息。
const WM_REPAINT: u32 = WM_APP;
/// 鼠标底下的像素至少这么不透明才算点在小组件上；阴影比这淡，点不进来。
const HIT_ALPHA: u8 = 160;
/// 阴影浓度：界面轮廓模糊后的不透明度乘上它。
const SHADOW_STRENGTH: f32 = 0.6;

/// GUI 入口：建窗口、跑消息循环，直到用户从右键菜单退出。
pub fn run(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: ConfigError, preview: Preview) {
    // 每块屏幕按各自的真实 DPI 换算。必须在建任何窗口之前设置，而且要和 explorer 一致：
    // 窗口等会儿要挂到 explorer 的桌面窗口底下，两边的 DPI 模式不同的话系统会强行改写我们这边的。
    unsafe {
        let desktop = FindWindowW(w!("Progman"), std::ptr::null());
        let mode = GetWindowDpiAwarenessContext(desktop);
        SetProcessDpiAwarenessContext(if mode.is_null() { DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 } else { mode });
    }

    let ctx = Context::default();
    app::install_fonts(&ctx);
    let mut app = App::new(Arc::clone(&cfg), bus, config_error).soft_shadow();
    app.forced_hover = preview.hover;
    app.forced_ppp = preview.ppp;
    if let Some(pos) = preview.position {
        app.set_panel_origin(pos);
    }
    // 还没记过位置（第一次运行）：面板放主屏右上角
    if app.panel_origin().is_none()
        && let Some(screen) = (unsafe { Screen::primary() })
    {
        let (count, columns) = {
            let config = cfg.lock().unwrap();
            (config.shown_providers().len(), config.display.columns)
        };
        app.set_panel_origin(screen.default_origin(cell::content_size(count, columns), screen.scale));
    }
    Widget::new(ctx, app).run();
}

/// exe 是 GUI 子系统：双击、开机自启时不会带出一个终端窗口。代价是从终端里跑命令行模式
/// （`--help` / `--once` / `--install` …）时默认不挂在任何终端上，输出没地方去。
/// 这里接回启动它的那个终端：句柄为空时系统会在接上后自动补好；本来就有效的句柄
/// （管道、重定向、Git Bash 的 pty）原样保留，所以不能也不该手动替换。
pub fn attach_console() {
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// 界面起不来时告诉用户。GUI 子系统没有终端可写，弹个系统对话框。
pub fn show_error(msg: &str) {
    let text: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "Agent-Quota-Display".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

// ───────────────────────── 屏幕、坐标 ─────────────────────────

/// 一块屏幕（物理像素）和它的缩放比。
#[derive(Clone, Copy)]
struct Screen {
    /// 整块屏幕。
    rect: RECT,
    /// 去掉任务栏之后的区域。
    work: RECT,
    /// 一个点等于多少物理像素。
    scale: f32,
}

impl Screen {
    unsafe fn of(monitor: HMONITOR) -> Option<Self> {
        unsafe {
            if monitor.is_null() {
                return None;
            }
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            let (mut dx, mut dy) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            Some(Self { rect: info.rcMonitor, work: info.rcWork, scale: dx as f32 / 96.0 })
        }
    }

    unsafe fn primary() -> Option<Self> {
        unsafe { Self::of(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)) }
    }

    unsafe fn of_window(hwnd: HWND) -> Option<Self> {
        unsafe { Self::of(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) }
    }

    /// 点 `pos`（屏幕上的点）落在哪块屏幕上；都不在时取离得最近的那块。
    fn containing(pos: Pos2, ppp: f32) -> Self {
        let distance = |screen: &Self| {
            let rect = screen.in_points(ppp);
            let dx = (rect.left() - pos.x).max(pos.x - rect.right()).max(0.0);
            let dy = (rect.top() - pos.y).max(pos.y - rect.bottom()).max(0.0);
            dx * dx + dy * dy
        };
        let nearest = unsafe {
            let mut screens = screens();
            screens.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
            screens.first().copied().or_else(|| Screen::primary())
        };
        nearest.unwrap_or(Self { rect: default_rect(), work: default_rect(), scale: 1.0 })
    }

    /// 这块屏幕的范围，换成点。`ppp` 是 egui 实际用的每点像素数（含 zoom）。
    fn in_points(&self, ppp: f32) -> Rect {
        let size = Vec2::new(
            (self.rect.right - self.rect.left) as f32 / ppp,
            (self.rect.bottom - self.rect.top) as f32 / ppp,
        );
        Rect::from_min_size(self.to_points(self.rect.left, self.rect.top, ppp), size)
    }

    /// 物理像素 → 点。以屏幕自己的左上角为基准换算：挪到缩放比不同的另一块屏幕上也不跑偏。
    fn to_points(&self, x: i32, y: i32, ppp: f32) -> Pos2 {
        Pos2::new(
            (x - self.rect.left) as f32 / ppp + self.rect.left as f32,
            (y - self.rect.top) as f32 / ppp + self.rect.top as f32,
        )
    }

    fn to_pixels(&self, pos: Pos2, ppp: f32) -> (i32, i32) {
        let px = (pos.x - self.rect.left as f32) * ppp + self.rect.left as f32;
        let py = (pos.y - self.rect.top as f32) * ppp + self.rect.top as f32;
        (px.round() as i32, py.round() as i32)
    }

    /// 第一次运行时面板放哪：工作区右上角，往里留一点。
    fn default_origin(&self, panel: Vec2, ppp: f32) -> Pos2 {
        let corner = self.to_points(self.work.right, self.work.top, ppp);
        Pos2::new(corner.x - panel.x - 32.0, corner.y + 32.0)
    }
}

/// 拿不到任何显示器信息时的兜底：当作一块 1080p、100% 缩放的主屏。
fn default_rect() -> RECT {
    RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
}

/// 所有屏幕。
unsafe fn screens() -> Vec<Screen> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        if let Some(screen) = unsafe { Screen::of(monitor) } {
            unsafe { (*(list as *mut Vec<Screen>)).push(screen) };
        }
        1
    }
    unsafe {
        let mut screens = Vec::new();
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect), &mut screens as *mut Vec<Screen> as LPARAM);
        screens
    }
}

/// 消息参数里打包的客户区坐标。
fn client_coords(lparam: LPARAM) -> (i32, i32) {
    ((lparam as i16) as i32, ((lparam >> 16) as i16) as i32)
}

fn zeroed_rect() -> RECT {
    unsafe { std::mem::zeroed() }
}

// ───────────────────────── 分层窗口的位图 ─────────────────────────

/// 交给 `UpdateLayeredWindow` 的那张 32 位 DIB（BGRA，自顶向下，直通 alpha）。
struct Layered {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    size: [i32; 2],
    bits: *mut u8,
}

impl Layered {
    fn new() -> Self {
        Self {
            dc: unsafe { CreateCompatibleDC(std::ptr::null_mut()) },
            bitmap: std::ptr::null_mut(),
            previous: std::ptr::null_mut(),
            size: [0; 2],
            bits: std::ptr::null_mut(),
        }
    }

    /// 放进一幅新画面；大小变了就换一张位图。
    fn update(&mut self, width: i32, height: i32, pixels: &[u8]) {
        unsafe {
            if self.size != [width, height] {
                if !self.bitmap.is_null() {
                    SelectObject(self.dc, self.previous);
                    DeleteObject(self.bitmap);
                }
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = width;
                info.bmiHeader.biHeight = -height; // 负数 = 自顶向下
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                info.bmiHeader.biCompression = BI_RGB;
                // 位图指针由 CreateDIBSection 写回：必须传 `self.bits` 自己的地址，
                // 不能传 `&mut self.bits.cast()`——那是一个临时指针变量，写到它里面就丢了。
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                self.bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                self.bits = bits.cast();
                self.previous = SelectObject(self.dc, self.bitmap);
                self.size = [width, height];
            }
            if !self.bits.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, pixels.len());
            }
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                SelectObject(self.dc, self.previous);
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
        }
    }
}

// ───────────────────────── 小组件 ─────────────────────────

struct Widget {
    ctx: Context,
    app: App,
    painter: Painter,
    layered: Layered,
    /// 攒着下一帧喂给 egui 的输入
    events: Vec<Event>,
    /// egui 这一帧里提出的最早的重画请求
    repaint: Arc<Mutex<Option<Duration>>>,
    cursor: CursorIcon,
    /// 屏幕的缩放比（系统 DPI，每个点多少物理像素）
    scale: f32,
    /// egui 实际用的每点像素数（= scale × zoom）；鼠标坐标按它换算
    ppp: f32,
    /// 按下还没松开的鼠标键；按着的时候抓着鼠标，拖出窗口也收得到
    held: Vec<PointerButton>,
    tracking_leave: bool,
    /// 窗口；被销毁时（比如 explorer 重启）清零，由看门狗重建
    hwnd: HWND,
    /// 挂在哪个桌面窗口底下；空 = 顶层兜底模式
    host: HWND,
    /// 已经投递了“马上重画”、还没处理：期间不重复投递
    frame_pending: bool,
    closing: bool,
    /// 是否把窗口挂进桌面（Progman）当子窗口。默认不挂：Windows 11 上父窗口为
    /// Progman 的 `WS_EX_LAYERED` 子窗口，`UpdateLayeredWindow` 会返回成功但合成器
    /// 不绘制——实测窗口完全不可见。默认改为顶层窗口插到 Progman 之后（见
    /// [`Widget::place_behind_windows`]）。想看旧行为可设 `AQD_ATTACH_DESKTOP=1`。
    attach_desktop: bool,
    start: Instant,
}

impl Widget {
    fn new(ctx: Context, app: App) -> Self {
        let repaint = Arc::new(Mutex::new(None));
        ctx.set_request_repaint_callback({
            let repaint = Arc::clone(&repaint);
            move |info| {
                let mut next = repaint.lock().unwrap();
                *next = Some(next.map_or(info.delay, |pending: Duration| pending.min(info.delay)));
            }
        });
        let ppp = ctx.pixels_per_point();
        Self {
            ctx,
            app,
            painter: Painter::new(),
            layered: Layered::new(),
            events: Vec::new(),
            repaint,
            cursor: CursorIcon::Default,
            scale: 1.0,
            ppp,
            held: Vec::new(),
            tracking_leave: false,
            hwnd: std::ptr::null_mut(),
            host: std::ptr::null_mut(),
            frame_pending: false,
            closing: false,
            attach_desktop: std::env::var_os("AQD_ATTACH_DESKTOP").is_some(),
            start: Instant::now(),
        }
    }

    /// 消息循环，直到窗口被关掉。
    fn run(mut self) {
        unsafe {
            SetTimer(std::ptr::null_mut(), TIMER_WATCHDOG, WATCHDOG_INTERVAL_MS, None);
            self.ensure_window();
            let mut msg: MSG = std::mem::zeroed();
            loop {
                if self.closing && self.hwnd.is_null() {
                    break;
                }
                // GetMessageW：0 = 收到 WM_QUIT，-1 = 出错
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    break;
                }
                // 看门狗是线程定时器，消息不带窗口
                if msg.hwnd.is_null() && msg.message == WM_TIMER {
                    self.watchdog();
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            KillTimer(std::ptr::null_mut(), TIMER_WATCHDOG);
        }
    }

    /// 建窗口（第一次，或 explorer 重启之后），画好第一帧、挂到桌面上，再显示出来。
    fn ensure_window(&mut self) {
        if !self.hwnd.is_null() || self.closing {
            return;
        }
        let Some(mut origin) = self.app.panel_origin() else {
            show_error(&crate::i18n::tr("无法确定面板位置，小组件启动失败。", "Could not determine the panel position; the widget failed to start."));
            std::process::exit(1);
        };
        let ppp = self.ctx.pixels_per_point();
        let screen = Screen::containing(origin, ppp);
        self.scale = screen.scale;
        let (mut x, mut y) = screen.to_pixels(self.app.window_origin(origin), ppp);
        // 记下的位置不在任何一块屏幕上（比如换了显示器）：退回主屏右上角
        if unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_null() {
            let panel = {
                let config = self.app.cfg.lock().unwrap();
                cell::content_size(config.shown_providers().len(), config.display.columns)
            };
            if let Some(primary) = unsafe { Screen::primary() } {
                origin = primary.default_origin(panel, ppp);
                self.app.set_panel_origin(origin);
                (x, y) = primary.to_pixels(self.app.window_origin(origin), ppp);
                self.scale = primary.scale;
            }
        }
        let (w, h) = (self.painter.size()[0] as i32, self.painter.size()[1] as i32);
        self.hwnd = unsafe { create_window(self as *mut Widget, x, y, w.max(1), h.max(1)) };
        if self.hwnd.is_null() {
            let detail = std::io::Error::last_os_error();
            show_error(&format!(
                "{}{detail}",
                crate::i18n::tr("创建窗口失败：", "Failed to create the window: ")
            ));
            std::process::exit(1);
        }
        self.frame();
        self.watchdog();
        if !self.hwnd.is_null() {
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            // 必须在窗口显示之后再排 z 序：对隐藏窗口 SetWindowPos 的插入位置
            // 不会生效，等窗口显示出来又会跑到最上面。
            self.place_behind_windows(self.hwnd);
        }
    }

    /// 跑一帧：把攒下的输入交给界面，画出来，贴到窗口上。
    fn frame(&mut self) {
        let hwnd = self.hwnd;
        if hwnd.is_null() {
            return;
        }
        let Some(screen) = (unsafe { Screen::of_window(hwnd) }) else { return };
        let (mut rect, mut client) = (zeroed_rect(), zeroed_rect());
        unsafe {
            GetWindowRect(hwnd, &mut rect);
            GetClientRect(hwnd, &mut client);
        }
        self.scale = screen.scale;
        // egui 的点 = 物理像素 / 实际每点像素数（含 zoom）。窗口尺寸、鼠标坐标都得按它换算，
        // 否则 zoom 放大的是内容而不是窗口，内容会被窗口边界裁掉。
        let ppp_in = self.ctx.pixels_per_point();
        let (width, height) = (client.right - client.left, client.bottom - client.top);
        let size = Vec2::new(width as f32 / ppp_in, height as f32 / ppp_in);
        let outer = Rect::from_min_size(screen.to_points(rect.left, rect.top, ppp_in), size);

        let mut viewports = ViewportIdMap::default();
        viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                outer_rect: Some(outer),
                inner_rect: Some(outer),
                monitor_size: Some(screen.in_points(ppp_in).size()),
                native_pixels_per_point: Some(screen.scale),
                ..Default::default()
            },
        );
        let input = RawInput {
            viewport_id: ViewportId::ROOT,
            viewports,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.start.elapsed().as_secs_f64()),
            predicted_dt: 1.0 / 60.0,
            events: std::mem::take(&mut self.events),
            focused: true,
            ..Default::default()
        };
        let FullOutput { platform_output, textures_delta, shapes, pixels_per_point, viewport_output, .. } =
            self.ctx.run_ui(input, |ui| self.app.ui(ui));
        self.cursor = platform_output.cursor_icon;
        self.ppp = pixels_per_point;

        // 界面想让窗口去哪、变多大
        let mut move_to = None;
        let mut resize_to = None;
        let mut commands: &[ViewportCommand] = &[];
        if let Some(viewport) = viewport_output.get(&ViewportId::ROOT) {
            commands = &viewport.commands;
        }
        for command in commands {
            match command {
                ViewportCommand::OuterPosition(pos) => move_to = Some(*pos),
                ViewportCommand::InnerSize(size) => resize_to = Some(*size),
                ViewportCommand::Close => self.closing = true,
                _ => {}
            }
        }
        if self.closing {
            unsafe { DestroyWindow(hwnd) };
            return;
        }

        let (x, y) = move_to.map_or((rect.left, rect.top), |pos| screen.to_pixels(pos, pixels_per_point));
        let (w, h) = resize_to.map_or((width, height), |s| ((s.x * pixels_per_point).round() as i32, (s.y * pixels_per_point).round() as i32));
        let (w, h) = (w.max(1), h.max(1));

        self.painter.set_size(w as u32, h as u32);
        self.painter.set_textures(textures_delta);
        let primitives = self.ctx.tessellate(shapes, pixels_per_point);
        self.painter.paint(&primitives, pixels_per_point);
        self.painter.shadow(SHADOW_SIGMA * pixels_per_point, SHADOW_DROP * pixels_per_point, SHADOW_STRENGTH);
        // 注意：不要在这里做「预乘 → 直通」。`UpdateLayeredWindow` 配 `AC_SRC_ALPHA`
        // 要求的正是预乘 alpha；转成直通会让圆角、抗锯齿边缘的颜色发白。

        unsafe {
            let pixels = self.painter.pixels();
            self.layered.update(w, h, pixels);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            // 位置和尺寸每帧都显式传入。只传 psize 而不传 ptDst 时，窗口位置保持不动、
            // 但内容能否重新合成在部分系统上并不可靠（实测 Win11 上画面根本不出现）；
            // 两者一起给才保证每次都完整更新。
            let mut pos = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let mut src = POINT { x: 0, y: 0 };
            let _ = UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &mut pos, &size, self.layered.dc, &mut src, 0, &blend, ULW_ALPHA);
        }
        self.schedule(hwnd);
    }

    /// 让下一帧尽快跑起来。投递过的消息排在已经等着的输入消息后面，所以鼠标连着来一串
    /// （移动、按下、松开）也只画一次；正在排队的期间不重复投递。
    fn request_frame(&mut self, hwnd: HWND) {
        if self.frame_pending {
            return;
        }
        self.frame_pending = unsafe { PostMessageW(hwnd, WM_REPAINT, 0, 0) } != 0;
    }

    /// 按 egui 的要求安排下一次重画。
    fn schedule(&mut self, hwnd: HWND) {
        let next = self.repaint.lock().unwrap().take();
        unsafe {
            KillTimer(hwnd, TIMER_REPAINT);
            match next {
                Some(delay) if delay.is_zero() => self.request_frame(hwnd),
                Some(delay) => {
                    SetTimer(hwnd, TIMER_REPAINT, delay.as_millis().clamp(1, u32::MAX as u128) as u32, None);
                }
                None => {}
            }
        }
    }

    /// 定期确认窗口还好好地待在桌面上。桌面窗口没了（explorer 重启）就重建 / 重挂。
    fn watchdog(&mut self) {
        if self.closing {
            return;
        }
        if self.hwnd.is_null() {
            self.ensure_window();
            return;
        }
        let hwnd = self.hwnd;
        if self.attach_desktop {
            let host = unsafe { desktop_host() };
            if host.is_null() {
                if self.host.is_null() {
                    self.place_behind_windows(hwnd);
                } else {
                    self.detach(hwnd);
                }
            } else if host != self.host || unsafe { GetParent(hwnd) } != host {
                self.attach(hwnd, host);
            }
        } else {
            // 顶层模式：始终回到“壁纸之上、普通窗口之下”的位置。
            self.place_behind_windows(hwnd);
        }
    }

    /// 把顶层窗口插到 Progman 之后：壁纸与桌面图标之上、所有普通窗口之下。
    ///
    /// 这就是小组件想要的“贴在桌面上”的层级。不能用 `HWND_BOTTOM`——那会沉到
    /// 壁纸窗口（WorkerW）底下，什么都看不见；也不能 `SetParent(Progman)` 当子窗口，
    /// 那会让分层窗口在 Win11 上不合成。`SetWindowPos(hwnd, Progman, …)` 是把窗口
    /// 直接排在 Progman 的 z 序后面，位置保持不动。
    fn place_behind_windows(&mut self, hwnd: HWND) {
        unsafe {
            let desktop = FindWindowW(w!("Progman"), std::ptr::null());
            if desktop.is_null() {
                return;
            }
            // 已经在位（Progman 的下一层就是自己）就不用再动，避免看门狗反复搬 z 序
            if GetWindow(hwnd, GW_HWNDNEXT) != desktop {
                SetWindowPos(hwnd, desktop, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// 挂到桌面窗口 `host` 底下，排在桌面图标上面。位置保持不动。
    fn attach(&mut self, hwnd: HWND, host: HWND) {
        unsafe {
            // 换成子窗口之后坐标是相对父窗口的：先换算，挂完再按原样挪回去
            let mut origin = POINT { x: 0, y: 0 };
            ClientToScreen(hwnd, &mut origin);
            ScreenToClient(host, &mut origin);
            SetParent(hwnd, host);
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_STYLE, ((style & !WS_POPUP) | WS_CHILD) as isize);
            SetWindowPos(hwnd, HWND_TOP, origin.x, origin.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            self.host = if GetParent(hwnd) == host { host } else { std::ptr::null_mut() };
        }
    }

    /// 不再当子窗口：变回顶层窗口，压到最底层。位置保持不动。
    fn detach(&mut self, hwnd: HWND) {
        unsafe {
            let mut rect = zeroed_rect();
            GetWindowRect(hwnd, &mut rect);
            SetParent(hwnd, std::ptr::null_mut());
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_STYLE, ((style & !WS_CHILD) | WS_POPUP) as isize);
            SetWindowPos(hwnd, HWND_BOTTOM, rect.left, rect.top, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
        self.host = std::ptr::null_mut();
    }

    /// 鼠标（客户区，物理像素）换算成点（按含 zoom 的实际每点像素数）。
    fn pointer(&self, lparam: LPARAM) -> Pos2 {
        let (x, y) = client_coords(lparam);
        Pos2::new(x as f32 / self.ppp, y as f32 / self.ppp)
    }

    fn mouse_moved(&mut self, hwnd: HWND, lparam: LPARAM) {
        self.events.push(Event::PointerMoved(self.pointer(lparam)));
        if !self.tracking_leave {
            let mut track: TRACKMOUSEEVENT = unsafe { std::mem::zeroed() };
            track.cbSize = std::mem::size_of::<TRACKMOUSEEVENT>() as u32;
            track.dwFlags = TME_LEAVE;
            track.hwndTrack = hwnd;
            self.tracking_leave = unsafe { TrackMouseEvent(&mut track) } != 0;
        }
    }

    fn mouse_button(&mut self, hwnd: HWND, lparam: LPARAM, button: PointerButton, pressed: bool) {
        let pos = self.pointer(lparam);
        self.events.push(Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
        if pressed {
            self.held.push(button);
            unsafe { SetCapture(hwnd) };
        } else {
            self.held.retain(|held| *held != button);
            if self.held.is_empty() {
                unsafe { ReleaseCapture() };
            }
        }
    }

    /// 鼠标抓取丢了（被别的窗口抢走，或者窗口没了）：按着的键一律当作已经松开。
    fn release_all(&mut self) {
        let pos = self.events.iter().rev().find_map(|event| match event {
            Event::PointerMoved(pos) => Some(*pos),
            Event::PointerButton { pos, .. } => Some(*pos),
            _ => None,
        });
        if let Some(pos) = pos {
            for button in self.held.drain(..) {
                self.events.push(Event::PointerButton { pos, button, pressed: false, modifiers: Default::default() });
            }
        } else {
            self.held.clear();
        }
    }

    /// 鼠标底下的像素够不够实：不够实（阴影、透明边距）就把点击放行给后面的窗口。
    fn hit_test(&self, hwnd: HWND, lparam: LPARAM) -> i32 {
        if !self.held.is_empty() {
            return HTCLIENT as i32;
        }
        let (x, y) = client_coords(lparam);
        let mut point = POINT { x, y };
        unsafe { ScreenToClient(hwnd, &mut point) };
        if self.painter.alpha_at(point.x as i64, point.y as i64) >= HIT_ALPHA {
            HTCLIENT as i32
        } else {
            HTTRANSPARENT
        }
    }
}

/// 桌面图标（SHELLDLL_DefView）所在的那个窗口：通常就是 Progman，
/// explorer 重启过之后可能是某个 WorkerW。
unsafe fn desktop_host() -> HWND {
    unsafe extern "system" fn has_icon_view(hwnd: HWND, found: LPARAM) -> i32 {
        let view = unsafe { FindWindowExW(hwnd, std::ptr::null_mut(), w!("SHELLDLL_DefView"), std::ptr::null()) };
        if view.is_null() {
            1
        } else {
            unsafe { *(found as *mut HWND) = hwnd };
            0 // 找到了就停
        }
    }
    unsafe {
        let mut found: HWND = std::ptr::null_mut();
        EnumWindows(Some(has_icon_view), &mut found as *mut HWND as LPARAM);
        found
    }
}

unsafe fn create_window(widget: *mut Widget, x: i32, y: i32, width: i32, height: i32) -> HWND {
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null()) as _;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0, // 不要 CS_DBLCLKS：用不着双击消息
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: CLASS_NAME,
            hIconSm: std::ptr::null_mut(),
        };
        // 第二次调用会报“类已存在”，无所谓
        RegisterClassExW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            CLASS_NAME,
            w!("Agent-Quota-Display"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            widget.cast(),
        )
    }
}

fn cursor_handle(icon: CursorIcon) -> HCURSOR {
    let name = match icon {
        CursorIcon::PointingHand => IDC_HAND,
        CursorIcon::Text => IDC_IBEAM,
        CursorIcon::ResizeHorizontal => IDC_SIZEWE,
        CursorIcon::ResizeVertical => IDC_SIZENS,
        _ => IDC_ARROW,
    };
    unsafe { LoadCursorW(std::ptr::null_mut(), name) }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        // GWLP_USERDATA 里是 Widget 的地址（WM_NCCREATE 时放进去，WM_NCDESTROY 时取掉）。
        // 窗口和 Widget 在同一个线程上，消息只会在 Widget 活着的时候送来。
        let widget = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Widget;
        if widget.is_null() {
            if msg == WM_NCCREATE {
                let create = &*(lparam as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let this = &mut *widget;
        // 输入要马上反映到画面上，不能等下一次定时重画
        let is_input = matches!(
            msg,
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP
                | WM_CAPTURECHANGED
        );
        match msg {
            WM_NCHITTEST => return this.hit_test(hwnd, lparam) as LRESULT,
            // 点小组件不激活任何窗口：这条消息先到我们手里，不往下传，桌面就不会变成活动窗口
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_SETCURSOR => {
                if (lparam & 0xffff) as u32 == HTCLIENT {
                    SetCursor(cursor_handle(this.cursor));
                    return 1;
                }
            }
            WM_MOUSEMOVE => this.mouse_moved(hwnd, lparam),
            WM_MOUSELEAVE => {
                this.tracking_leave = false;
                this.events.push(Event::PointerGone);
            }
            WM_LBUTTONDOWN => this.mouse_button(hwnd, lparam, PointerButton::Primary, true),
            WM_LBUTTONUP => this.mouse_button(hwnd, lparam, PointerButton::Primary, false),
            WM_RBUTTONDOWN => this.mouse_button(hwnd, lparam, PointerButton::Secondary, true),
            WM_RBUTTONUP => this.mouse_button(hwnd, lparam, PointerButton::Secondary, false),
            WM_MBUTTONDOWN => this.mouse_button(hwnd, lparam, PointerButton::Middle, true),
            WM_MBUTTONUP => this.mouse_button(hwnd, lparam, PointerButton::Middle, false),
            WM_CAPTURECHANGED => this.release_all(),
            WM_TIMER => {
                if wparam == TIMER_REPAINT {
                    KillTimer(hwnd, TIMER_REPAINT);
                    this.frame();
                }
            }
            WM_REPAINT => {
                this.frame_pending = false;
                this.frame();
            }
            // 挪了位置 / 改了大小：下一帧按新的窗口矩形来
            WM_WINDOWPOSCHANGED => this.request_frame(hwnd),
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                this.hwnd = std::ptr::null_mut();
                this.held.clear();
                this.tracking_leave = false;
                if this.closing {
                    PostQuitMessage(0);
                }
                // 不是自己要关的：多半是 explorer 重启，把桌面窗口连同我们一起销毁了。
                // 看门狗定时器会发现窗口没了，重建一个。
            }
            _ => {}
        }
        if is_input {
            this.request_frame(hwnd);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

// ───────── 开机自启（注册表 HKCU\Software\Microsoft\Windows\CurrentVersion\Run） ─────────

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "AgentQuotaDisplay";

pub fn install_autostart() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    key.set_value(VALUE_NAME, &format!("\"{}\"", exe.display()))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn uninstall_autostart() -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_WRITE)
        .map_err(|e| e.to_string())?;
    key.delete_value(VALUE_NAME).map_err(|e| e.to_string())?;
    Ok(())
}
