//! 中文字体：egui 默认字体不含 CJK 字形，运行时从系统字体里挑一个能解析的加载。
//! 找不到就把 egui 默认字体原样留下（界面会显示方块，但功能不受影响）。

use egui::{Context, FontData, FontDefinitions};

/// 各系统上常见的中文字体（优先 ttf——egui 的字体解析器不支持 ttc 集合容器）。
const CANDIDATES: &[&str] = &[
    // macOS：Supplemental 里的 Arial Unicode 是纯 ttf 且包含中日韩字形
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Osaka.ttf",
    // Windows
    "C:\\Windows\\Fonts\\simhei.ttf",
    "C:\\Windows\\Fonts\\Deng.ttf",
    "C:\\Windows\\Fonts\\msyh.ttf", // msyh 通常为 ttc；万一发行版提供 ttf 就能用
];

pub fn install_cjk_font(ctx: &Context) {
    let mut definitions = FontDefinitions::default();
    let mut loaded: Option<(&'static str, Vec<u8>)> = None;
    for path in CANDIDATES {
        match std::fs::read(path) {
            Ok(bytes) => {
                loaded = Some((path, bytes));
                break;
            }
            Err(_) => continue,
        }
    }
    if let Some((_path, bytes)) = loaded {
        definitions.font_data.insert("cjk".to_owned(), std::sync::Arc::new(FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(list) = definitions.families.get_mut(&family) {
                list.insert(0, "cjk".to_owned());
            }
        }
        ctx.set_fonts(definitions);
    } else {
        eprintln!("未找到可用的系统中文字体（试过 {}），中文可能显示为方块", CANDIDATES.join("、"));
    }
}
