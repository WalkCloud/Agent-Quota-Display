//! 本地数据文件：额度缓存、窗口位置。全部在 ~/.agent-quota-display/ 下，原子写入。

use std::collections::BTreeMap;
use std::path::Path;

use crate::config::{cache_path, data_dir, position_path};
use crate::model::ProviderSnapshot;

/// 原子写：先写临时文件再改名，避免读到写了一半的内容。
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// provider id → 快照 的缓存文件。
#[derive(Default)]
pub struct QuotaCache {
    pub snapshots: BTreeMap<String, ProviderSnapshot>,
}

impl QuotaCache {
    pub fn load() -> Self {
        let text = match std::fs::read_to_string(cache_path()) {
            Ok(t) => t,
            Err(_) => return Self::default(),
        };
        match serde_json::from_str::<BTreeMap<String, ProviderSnapshot>>(&text) {
            Ok(map) => Self { snapshots: map },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.snapshots) {
            let _ = write_atomic(&cache_path(), &text);
        }
    }
}

/// 桌面小组件的位置（窗口左上角，屏幕坐标）。
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

impl Position {
    pub fn load() -> Option<Self> {
        let text = std::fs::read_to_string(position_path()).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(x: f32, y: f32) {
        let _ = write_atomic(&position_path(), &format!("{{\"x\":{x},\"y\":{y}}}"));
    }
}

/// 打开数据目录（右键菜单用）。
pub fn open_data_dir() {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = open::that(data_dir());
}
