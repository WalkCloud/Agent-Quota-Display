//! 字体：内置 Inter（拉丁字母与数字，SIL OFL 1.1，文件和许可见 assets/fonts/），
//! 中文等其它文字交给 eframe 的系统字体回退（macOS 用苹方，Windows 用微软雅黑）。
//!
//! 这样做的好处：数字和字母在各个平台上字形一致、多一个半粗字重可以做层次，
//! 又不必自带几 MB 的中文字体；换一台机器中文也不会变方块。

use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily, FontId};

static INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
static INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

/// 半粗字体族的名字（数字、名称用）。
const SEMIBOLD: &str = "semibold";

/// 常规字体。
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// 半粗字体。中文没有对应的字重，会由系统字体按常规字重补上。
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn install(ctx: &Context) {
    let mut definitions = FontDefinitions::default();
    definitions
        .font_data
        .insert("inter".to_owned(), Arc::new(FontData::from_static(INTER_REGULAR)));
    definitions
        .font_data
        .insert("inter-semibold".to_owned(), Arc::new(FontData::from_static(INTER_SEMIBOLD)));

    // egui 默认的 Ubuntu-Light 太细，小字号在深色底上发虚，换成 Inter；
    // 默认字体里的表情 / 图标字体保留在后面兜底。
    let fallback: Vec<String> = definitions
        .families
        .remove(&FontFamily::Proportional)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name != "Ubuntu-Light")
        .collect();

    let mut proportional = vec!["inter".to_owned()];
    proportional.extend(fallback.iter().cloned());
    let mut semibold_family = vec!["inter-semibold".to_owned()];
    semibold_family.extend(fallback);

    definitions.families.insert(FontFamily::Proportional, proportional);
    definitions.families.insert(FontFamily::Name(SEMIBOLD.into()), semibold_family);
    ctx.set_fonts(definitions);
}
