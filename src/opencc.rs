// src/opencc.rs — OpenCC 簡繁轉換後處理（純 Rust，內嵌 OpenCC 詞典）
//
// 使用 zhhz（OpenCC 的純 Rust 重實現，詞典在編譯期內嵌）：
//   - 無 C++ / pkg-config / 系統 OpenCC 依賴
//   - 無運行時詞典檔案，單 exe 即可
// 轉換配置預設 S2HK（簡體 → 香港繁體標準），可在 voice_ime.toml 修改。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use zhhz::{Config, Converter};

/// 是否啓用轉換
static ENABLED: AtomicBool = AtomicBool::new(false);

/// 全局單例：詞典只載入一次
static CONVERTER: OnceLock<Mutex<Converter>> = OnceLock::new();

/// 初始化全局轉換器（程式內只生效一次）
pub fn init(enabled: bool, config_name: &str) {
    if !enabled {
        log::info!("OpenCC: 已停用（按模型原始文字輸出）");
        return;
    }

    let cfg = match Config::parse(config_name) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("OpenCC 配置 '{}' 無效，回退 s2hk：{}", config_name, e);
            Config::S2hk
        }
    };

    match CONVERTER.set(Mutex::new(Converter::new(cfg))) {
        Ok(()) => {
            ENABLED.store(true, Ordering::Relaxed);
            log::info!("OpenCC: {} ({})", cfg.name(), cfg.description());
        }
        Err(_) => {
            // 已初始化，忽略重複調用
            ENABLED.store(true, Ordering::Relaxed);
        }
    }
}

/// 簡 → 繁（香港）轉換；未初始化或未啓用時原樣返回
pub fn convert(text: &str) -> String {
    if text.is_empty() || !ENABLED.load(Ordering::Relaxed) {
        return text.to_string();
    }
    match CONVERTER.get() {
        Some(c) => match c.lock() {
            Ok(c) => c.convert(text),
            Err(poisoned) => poisoned.into_inner().convert(text),
        },
        None => text.to_string(),
    }
}

/// 繁 → 簡（比對用；熱詞表可能被使用者寫成繁體，需與模型輸出的簡體對齊）
pub fn to_simplified(text: &str) -> String {
    static T2S: OnceLock<Mutex<Converter>> = OnceLock::new();
    let conv = T2S.get_or_init(|| Mutex::new(Converter::new(Config::T2s)));
    match conv.lock() {
        Ok(c) => c.convert(text),
        Err(poisoned) => poisoned.into_inner().convert(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s2hk_conversion() {
        init(true, "s2hk");
        assert_eq!(convert("计算机软件"), "計算機軟件");
        // 英數與標點應原樣保留
        assert_eq!(convert("Hello 123"), "Hello 123");
    }

    #[test]
    fn test_disabled_passthrough() {
        // 僅驗證空字串路徑
        assert_eq!(convert(""), "");
    }
}
