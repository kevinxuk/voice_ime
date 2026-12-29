// src/config.rs — 設定管理（支援 Transducer / SenseVoice 雙模型）
//
// 讀取順序：exe 同目錄的 voice_ime.toml → 目前工作目錄的 voice_ime.toml。
// 找不到檔案（或解析失敗）時沿用預設值，並在首次啟動時寫出一份帶註解的範本。

use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub asr: AsrConfig,
    #[serde(default)]
    pub audio: AudioConfig,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub opencc: OpenccConfig,
    #[serde(default)]
    pub numbers: NumbersConfig,
    #[serde(default)]
    pub hotwords: HotwordConfig,
}

/// 中文數字 → 阿拉伯數字設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NumbersConfig {
    /// true / 未設定 = 轉換成阿拉伯數字（預設開啟）
    pub enabled: bool,
    /// "smart"（預設）= 只轉換明確是數字的片段：
    ///   含單位（三百五十→350）、兩位以上數字串（二零二六→2026）、
    ///   單一數字＋量詞（兩隻→2隻）、第＋數字（第一→第1）；
    ///   一起、十分好、百姓、萬一 等日常用語保持原樣。
    /// "always" = 所有中文數字一律轉換（一起→1起、十分好→10分好、
    ///   百姓→100姓、萬一→11000），適合報數、金額、地址、型號。
    pub mode: String,
    /// 「百分之三十」→「30%」
    pub percent: bool,
    /// 「三點五」→「3.5」
    pub decimal: bool,
}

impl Default for NumbersConfig {
    fn default() -> Self {
        Self { enabled: true, mode: "smart".into(), percent: true, decimal: true }
    }
}

/// 熱詞後處理設定（SenseVoice 等無解碼期熱詞的模型靠這層補救）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotwordConfig {
    /// true / 未設定 = 對辨識結果做同音熱詞糾正（預設）
    pub post_correct: bool,
    /// 最短比對字數；2 字詞易誤改，設 3 可只糾正 3 字以上
    pub min_chars: usize,
}

impl Default for HotwordConfig {
    fn default() -> Self {
        Self { post_correct: true, min_chars: 2 }
    }
}

/// 簡繁轉換（OpenCC S2HK）設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenccConfig {
    /// true = 輸出香港繁體；false / 未設定 = 保留模型原始簡體（預設）
    pub enabled: bool,
    /// OpenCC 配置名：s2hk（香港繁體）/ s2t / s2tw / s2twp 等
    pub config: String,
}

impl Default for OpenccConfig {
    fn default() -> Self {
        Self { enabled: false, config: "s2hk".into() }
    }
}

/// 浮動視窗（波紋 + 文字預覽）設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// true = 顯示波紋與文字預覽；false / 未設定 = 純後台靜默，無任何視窗（預設）
    pub enabled: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self { enabled: false }
    }
}

/// ASR 設定（支援 transducer / sense_voice 兩種模型）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AsrConfig {
    pub n_threads: i32,
    /// "transducer" | "sense_voice"
    pub model_type: String,
    // 注意：這些欄位不可加 #[serde(default)]，
    // 欄位層級的 default 會用 String::default()（空字串）覆蓋下列 AsrConfig 的預設檔名，
    // 導致設定檔沒寫時模型路徑變成 "models/" 而建立失敗。
    /// Transducer 模型檔案（model_type = "transducer" 時使用）
    pub encoder: String,
    pub decoder: String,
    pub joiner: String,
    /// SenseVoice 模型檔案（model_type = "sense_voice" 時使用）
    pub sense_voice_model: String,
    /// SenseVoice 專用 tokens 檔案
    pub sense_voice_tokens: String,
}

impl Default for AsrConfig {
    fn default() -> Self {
        Self {
            n_threads: 4,
            model_type: "transducer".into(),
            encoder: "encoder-epoch-99-avg-1.int8.onnx".into(),
            decoder: "decoder-epoch-99-avg-1.onnx".into(),
            joiner: "joiner-epoch-99-avg-1.int8.onnx".into(),
            sense_voice_model: "sense_voice_model.int8.onnx".into(),
            sense_voice_tokens: "sense_voice_tokens.txt".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub sample_rate: u32,
    pub channels: i32,
    pub vad_threshold: f32,
    pub silence_duration_ms: u64,
    pub min_speech_duration_ms: u64,
    pub buffer_frames: u32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sample_rate: 16000,
            channels: 1,
            vad_threshold: 0.01,
            silence_duration_ms: 500,
            min_speech_duration_ms: 300,
            buffer_frames: 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// 按住錄音的熱鍵："RightAlt"（預設）/ "CapsLock" / "Ctrl+Alt+V" 等
    pub toggle: String,
    /// 退出程式的組合鍵，留空則停用
    #[serde(default = "default_quit_hotkey")]
    pub quit: String,
}

fn default_quit_hotkey() -> String {
    "Ctrl+Alt+Q".into()
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle: "RightAlt".into(),
            quit: default_quit_hotkey(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            asr: AsrConfig::default(),
            audio: AudioConfig::default(),
            hotkey: HotkeyConfig::default(),
            ui: UiConfig::default(),
            opencc: OpenccConfig::default(),
            numbers: NumbersConfig::default(),
            hotwords: HotwordConfig::default(),
        }
    }
}

/// 首次啟動時寫出的設定範本（同時是 repo 裡的 voice_ime.toml）
pub const DEFAULT_TOML: &str = r#"# voice_ime 設定檔
#
# 只列出最常用的參數；沒寫的項目一律沿用預設值。
# 檔案位置：voice_ime.exe 同目錄。修改後重新啟動程式生效。

[hotkey]
# 按住說話的鍵：RightAlt（預設）/ CapsLock / Ctrl+Alt+V 等
toggle = "RightAlt"
# 退出程式的組合鍵；留空 = 停用
quit = "Ctrl+Alt+Q"

[ui]
# true = 顯示波紋與文字預覽（錄音時按 Esc 可糾錯）
# false = 純後台，無任何視窗，辨識完成立即上屏（預設）
enabled = false

[opencc]
# true = 輸出香港繁體；false = 保留模型原始簡體（預設）
enabled = false
# 轉換配置：s2hk（香港）/ s2t（通用繁體）/ s2tw / s2twp
config = "s2hk"

[numbers]
# 中文數字 → 阿拉伯數字（預設開啟）
# 例：三百五十元 → 350元、二零二六年 → 2026年、三點五 → 3.5
enabled = true
# smart（預設）：只轉換「明確是數字」的片段，避免誤轉日常用語
#   會轉：含單位（三百五十→350）、兩位以上數字串（二零二六→2026）、
#         單一數字＋量詞（兩隻→2隻）、第＋數字（第一→第1）
#   不轉：一起、一定要、十分好、百姓、萬一、兩三個人（保持原樣）
# always：所有中文數字一律轉換，適合報數、金額、地址、型號
#   一起→1起、十分好→10分好、百姓→100姓、萬一→11000、兩三個人→23個人
mode = "smart"
# 「百分之三十」→「30%」
percent = true
# 「三點五」→「3.5」；false = 保留「三點五」
decimal = true

[hotwords]
# SenseVoice 沒有解碼期熱詞，改用「後處理同音糾正」把辨識結果拉回熱詞表
# true = 啟用（預設）；false = 停用（transducer 模式本身有 BPE 熱詞）
post_correct = true
# 最短比對字數：2 字詞容易誤改，改成 3 就只糾正 3 字以上的熱詞
min_chars = 2

[asr]
# CPU 執行緒數；模型太慢可調高
n_threads = 4
# transducer（預設，支援熱詞）/ sense_voice（較準、自帶標點）
model_type = "transducer"
"#;

impl AppConfig {
    pub fn load(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&content)?)
    }

    /// voice_ime.toml 的位置：exe 同目錄優先，其次目前工作目錄
    pub fn config_path() -> PathBuf {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let beside_exe = exe_dir.join("voice_ime.toml");
        if beside_exe.exists() {
            return beside_exe;
        }
        let cwd = PathBuf::from("voice_ime.toml");
        if cwd.exists() {
            return cwd;
        }
        beside_exe
    }

    pub fn load_or_default() -> Self {
        let path = Self::config_path();
        match Self::load(&path) {
            Ok(c) => {
                log::info!("已載入 {}", path.display());
                c
            }
            Err(e) => {
                // 讀不到配置時沿用預設值（浮動視窗關、簡繁轉換關、數字轉換開）
                log::info!("未載入 {}（{}），使用預設值", path.display(), e);
                Self::default()
            }
        }
    }

    /// 首次啟動：沒有 voice_ime.toml 就寫出一份帶教學註解的範本
    pub fn ensure_default_file() {
        let path = Self::config_path();
        if path.exists() {
            return;
        }
        match std::fs::write(&path, DEFAULT_TOML) {
            Ok(()) => log::info!("已建立設定範本 {}", path.display()),
            Err(e) => log::warn!("無法寫出 {}：{}", path.display(), e),
        }
    }

    pub fn model_dir(&self) -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("models")
    }

    pub fn model_dir_str(&self) -> String { self.model_dir().to_string_lossy().to_string() }
    pub fn tokens_file(&self) -> PathBuf { self.model_dir().join("tokens.txt") }
    pub fn tokens_file_str(&self) -> String { self.tokens_file().to_string_lossy().to_string() }
    pub fn hotwords_file(&self) -> PathBuf { self.model_dir().join("hotwords.txt") }
    pub fn commands_file(&self) -> PathBuf { self.model_dir().join("commands.toml") }

    pub fn is_sense_voice(&self) -> bool {
        self.asr.model_type.to_lowercase() == "sense_voice"
            || self.asr.model_type.to_lowercase() == "sensevoice"
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        let dir = self.model_dir();
        if !dir.exists() { anyhow::bail!("模型目錄不存在: {}", dir.display()); }
        // tokens.txt 只有 Transducer 模式才會用到
        if !self.is_sense_voice() && !self.tokens_file().exists() {
            anyhow::bail!("tokens.txt 不存在: {}", self.tokens_file().display());
        }
        // 檢查模型檔案（空檔名也要擋下來，否則會變成 "models/" 這種路徑）
        let mut need: Vec<(&str, &str)> = Vec::new();
        if self.is_sense_voice() {
            need.push(("sense_voice_model", &self.asr.sense_voice_model));
            need.push(("sense_voice_tokens", &self.asr.sense_voice_tokens));
        } else {
            need.push(("encoder", &self.asr.encoder));
            need.push(("decoder", &self.asr.decoder));
            need.push(("joiner", &self.asr.joiner));
        }
        for (name, file) in need {
            if file.trim().is_empty() {
                anyhow::bail!("[asr] {name} 未設定（請在 voice_ime.toml 填入檔名）");
            }
            let p = dir.join(file);
            if !p.exists() {
                anyhow::bail!("[asr] {name} 不存在: {}", p.display());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values_match_spec() {
        // 讀不到配置時的預設：純背景（不顯示浮動視窗）、簡繁轉換關（輸出簡體）
        let c = AppConfig::default();
        assert!(!c.ui.enabled);
        assert!(!c.opencc.enabled);
        assert_eq!(c.opencc.config, "s2hk");
        assert!(c.numbers.enabled);
        assert_eq!(c.numbers.mode, "smart");
        assert_eq!(c.hotkey.toggle, "RightAlt");
    }

    #[test]
    fn template_parses_and_uses_expected_defaults() {
        let c: AppConfig = toml::from_str(DEFAULT_TOML).expect("設定範本必須可解析");
        assert!(!c.ui.enabled);
        assert!(!c.opencc.enabled);
        assert_eq!(c.asr.n_threads, 4);
        assert!(c.numbers.enabled);
        assert!(c.numbers.percent);
        assert!(c.numbers.decimal);
    }

    #[test]
    fn partial_sections_fall_back_to_defaults() {
        let c: AppConfig = toml::from_str("[ui]\n\n[opencc]\nconfig = \"s2t\"\n").unwrap();
        assert!(!c.ui.enabled);
        assert!(!c.opencc.enabled);
        assert_eq!(c.opencc.config, "s2t");
        assert_eq!(c.hotkey.quit, "Ctrl+Alt+Q");
    }

    #[test]
    fn partial_asr_section_keeps_model_file_defaults() {
        // 回歸測試：設定檔只寫 model_type 時，模型檔名不可變成空字串
        let c: AppConfig =
            toml::from_str("[asr]\nmodel_type = \"sense_voice\"\n").unwrap();
        assert_eq!(c.asr.n_threads, 4);
        assert_eq!(c.asr.sense_voice_model, "sense_voice_model.int8.onnx");
        assert_eq!(c.asr.sense_voice_tokens, "sense_voice_tokens.txt");
        assert_eq!(c.asr.encoder, "encoder-epoch-99-avg-1.int8.onnx");
        assert_eq!(c.asr.decoder, "decoder-epoch-99-avg-1.onnx");
        assert_eq!(c.asr.joiner, "joiner-epoch-99-avg-1.int8.onnx");
    }

    #[test]
    fn hotwords_post_correct_defaults_on() {
        // 未寫 [hotwords] 時預設開啟後處理，最短 2 字
        let c: AppConfig = toml::from_str("[asr]\nmodel_type = \"sense_voice\"\n").unwrap();
        assert!(c.hotwords.post_correct);
        assert_eq!(c.hotwords.min_chars, 2);

        let c: AppConfig = toml::from_str("[hotwords]\nmin_chars = 3\n").unwrap();
        assert!(c.hotwords.post_correct);
        assert_eq!(c.hotwords.min_chars, 3);
    }

    #[test]
    fn repo_config_file_matches_template() {
        // repo 根目錄的 voice_ime.toml 必須和程式內建範本一致
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("voice_ime.toml");
        let text = std::fs::read_to_string(root)
            .expect("缺少 voice_ime.toml")
            .replace("\r\n", "\n");
        assert_eq!(text.trim_end(), DEFAULT_TOML.trim_end());
    }
}