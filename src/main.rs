// src/main.rs — Voice IME v0.6.0
// 按住熱鍵錄音 → 流式解碼 → 糾錯+標點 →（可選）預覽 → 自動上屏
//
// [ui] enabled = false（預設）：純後台，無任何視窗，辨識完成立即上屏
// [ui] enabled = true       ：顯示波紋與文字預覽，錄音中可按 Esc 取消
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod asr;
mod audio;
mod bigram;
mod commands;
mod config;
mod correct;
mod dialog;
mod hotkey;
mod hotwords;
mod normalize;
mod numbers;
mod opencc;
mod output;
mod preview;
mod punctuation;
mod settings;
mod tray;
mod ui;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::asr::StreamHandle;
use crate::commands::{Action, MatchResult};

/// 預覽停留時間（毫秒），期間按 Esc 可糾錯
const PREVIEW_MS: u64 = 1500;
/// 鬆開熱鍵後等待音訊回調收尾的時間
const DRAIN_MS: u64 = 100;
/// 主循環間隔
const LOOP_MS: u64 = 15;

/// 應用狀態機
enum AppState {
    Idle,
    Recording { handle: StreamHandle, start: Instant },
    Previewing { text: String, start: Instant },
}

/// 浮動視窗相關的控制代碼（[ui] enabled = false 時為 None）
struct Ui {
    phase: Arc<AtomicU8>,
    progress: Arc<AtomicU8>,
    energy: Arc<AtomicU8>,
    flash: Arc<AtomicU8>,
    open_settings: Arc<AtomicBool>,
    preview: preview::PreviewWindow,
    model_dir: PathBuf,
}

struct App {
    asr: asr::AsrEngine,
    corrector: correct::CorrectionEngine,
    hotwords: hotwords::HotwordCorrector,
    cmd_engine: commands::CommandEngine,
    keyboard: output::KeyboardOutput,
    numbers: config::NumbersConfig,
    ui: Option<Ui>,
    audio_rx: mpsc::Receiver<Vec<f32>>,
    hk_rx: crossbeam_channel::Receiver<hotkey::HotkeyEvent>,
    quit: Arc<AtomicBool>,
}

impl App {
    fn run(&mut self) {
        let mut state = AppState::Idle;

        loop {
            if self.quit.load(Ordering::Relaxed) {
                break;
            }

            // 波紋右鍵選單的「設定」
            if let Some(ui) = &self.ui {
                if ui.open_settings.swap(false, Ordering::Relaxed) {
                    settings::open_settings(&ui.model_dir);
                }
            }

            // 熱鍵事件
            while let Ok(ev) = self.hk_rx.try_recv() {
                match ev {
                    hotkey::HotkeyEvent::KeyDown => {
                        if matches!(state, AppState::Idle) {
                            let handle = self.asr.new_stream();
                            if let Some(ui) = &self.ui {
                                ui.phase.store(2, Ordering::Relaxed);
                                ui.preview.show_text("錄音中...");
                            }
                            state = AppState::Recording { handle, start: Instant::now() };
                            log::info!("🎙 錄音中...");
                        }
                    }
                    hotkey::HotkeyEvent::KeyUp => {
                        if let AppState::Recording { mut handle, start } =
                            std::mem::replace(&mut state, AppState::Idle)
                        {
                            self.drain_audio(&mut handle);
                            thread::sleep(Duration::from_millis(DRAIN_MS));
                            self.drain_audio(&mut handle);

                            let raw = self.asr.finish_stream(&mut handle).trim().to_string();
                            let dur = start.elapsed().as_millis();
                            self.handle_result(raw, dur, &mut state);
                            if let Some(ui) = &self.ui {
                                if !matches!(state, AppState::Previewing { .. }) {
                                    ui.phase.store(1, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                    hotkey::HotkeyEvent::EscPressed => {
                        match std::mem::replace(&mut state, AppState::Idle) {
                            AppState::Recording { .. } => {
                                log::info!("已取消本次錄音");
                                if let Some(ui) = &self.ui {
                                    ui.preview.hide();
                                    ui.phase.store(1, Ordering::Relaxed);
                                }
                            }
                            AppState::Previewing { text, .. } => {
                                self.handle_correction(&text);
                            }
                            AppState::Idle => {}
                        }
                    }
                    hotkey::HotkeyEvent::Quit => {
                        log::info!("收到退出熱鍵，程式退出");
                        self.quit.store(true, Ordering::Relaxed);
                    }
                }
            }

            // 錄音中：餵音訊 +（可選）即時預覽
            if let AppState::Recording { ref mut handle, .. } = state {
                while let Ok(samples) = self.audio_rx.try_recv() {
                    if !samples.is_empty() {
                        self.asr.feed_and_decode(handle, &samples);
                    }
                }
                if let Some(ui) = &self.ui {
                    let partial = self.asr.partial_result(handle);
                    if !partial.is_empty() {
                        ui.preview.update_text(&partial);
                    }
                }
            }

            // 預覽 → 逾時自動上屏
            if let AppState::Previewing { ref text, ref start } = state {
                if start.elapsed() >= Duration::from_millis(PREVIEW_MS) {
                    let text = text.clone();
                    self.output(&text);
                    if let Some(ui) = &self.ui {
                        ui.preview.hide();
                        ui.phase.store(1, Ordering::Relaxed);
                    }
                    state = AppState::Idle;
                }
            }

            // 閒置：丟棄音訊
            if matches!(state, AppState::Idle) {
                while self.audio_rx.try_recv().is_ok() {}
                if let Some(ui) = &self.ui {
                    ui.energy.store(0, Ordering::Relaxed);
                }
            }

            thread::sleep(Duration::from_millis(LOOP_MS));
        }

        self.corrector.flush();
    }

    /// 辨識完成：命令 → 糾錯+標點 → 預覽或直接上屏
    fn handle_result(&mut self, raw: String, dur: u128, state: &mut AppState) {
        if raw.is_empty() {
            log::info!("未識別到語音（{}ms）", dur);
            return;
        }

        // 0) 熱詞後處理：同音糾正（SenseVoice 沒有解碼期熱詞，靠這層補）
        let hot = self.hotwords.correct(&raw);
        if hot != raw {
            log::info!("🔥 熱詞糾正: {} → {}", raw, hot);
        }

        // 1) OpenCC（可選）：簡 → 繁，預設關閉（保留簡體）
        let converted = opencc::convert(&hot);

        // 2) 英文縮寫空格修復："H T M L" → "HTML"
        let normalized = normalize::join_letter_spacing(&converted);

        // 語音命令（轉換後文字優先，其次熱詞糾正後／原始文字）
        let matched = match self.cmd_engine.match_text(&normalized) {
            MatchResult::Matched(action) => Some(action),
            MatchResult::NoMatch => match self.cmd_engine.match_text(&converted) {
                MatchResult::Matched(action) => Some(action),
                MatchResult::NoMatch => match self.cmd_engine.match_text(&hot) {
                    MatchResult::Matched(action) => Some(action),
                    MatchResult::NoMatch => match self.cmd_engine.match_text(&raw) {
                        MatchResult::Matched(action) => Some(action),
                        MatchResult::NoMatch => None,
                    },
                },
            },
        };
        if let Some(action) = matched {
            log::info!("🎯 命令: {} → {:?}", normalized, action);
            if let Some(ui) = &self.ui {
                ui.flash.store(15, Ordering::Relaxed);
            }
            self.execute_action(action);
            return;
        }

        let corrected = self.corrector.correct(&normalized);
        // 中文數字 → 阿拉伯數字（預設開啟；純阿拉伯數字原樣保留）
        let numbered = numbers::convert(&corrected, &self.numbers);
        let final_text = if self.asr.is_sense_voice() {
            numbered // SenseVoice 自帶標點
        } else {
            punctuation::add_punctuation(&numbered)
        };
        log::info!("🎤 {} ({}ms)", final_text, dur);

        match &self.ui {
            Some(ui) => {
                ui.preview.show_text(&final_text);
                *state = AppState::Previewing { text: final_text, start: Instant::now() };
            }
            None => self.output(&final_text),
        }
    }

    /// 上屏 + 自學習
    fn output(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Err(e) = self.keyboard.send_text(text) {
            log::error!("輸出失敗: {}", e);
        }
        self.corrector.record(text);
        log::info!("📤 {}", text);
    }

    /// 預覽期間按 Esc：跳出糾錯對話框
    fn handle_correction(&mut self, text: &str) {
        if let Some(ui) = &self.ui {
            ui.preview.hide();
            ui.phase.store(1, Ordering::Relaxed);
        }

        let Some(corrected) = dialog::show_correction_dialog(text) else {
            return;
        };
        if corrected != text && !corrected.is_empty() {
            self.corrector.learn_from_correction(text, &corrected);
        }
        if !corrected.is_empty() {
            self.output(&corrected);
            log::info!("📤 已輸出（糾正）: {}", corrected);
        }
    }

    fn drain_audio(&mut self, handle: &mut StreamHandle) {
        while let Ok(samples) = self.audio_rx.try_recv() {
            if !samples.is_empty() {
                self.asr.feed_and_decode(handle, &samples);
            }
        }
    }

    fn execute_action(&mut self, action: Action) {
        match action {
            Action::Launch(t) => { commands::exec_launch(&t).ok(); }
            Action::OpenUrl(u) => { commands::exec_open_url(&u).ok(); }
            Action::Hotkey(steps) => { commands::exec_hotkey(&steps).ok(); }
            Action::Text(t) => { self.keyboard.send_text(&t).ok(); }
        }
    }
}

fn main() {
    init_logging();

    config::AppConfig::ensure_default_file();
    let config = config::AppConfig::load_or_default();
    if let Err(e) = config.validate() {
        log::error!("{}", e);
        return;
    }

    let quit = Arc::new(AtomicBool::new(false));
    // 托盤「重新啟動」：標記後由主執行緒清理資源再啟動新進程
    let restart = Arc::new(AtomicBool::new(false));

    // OpenCC 全局單例（預設關閉，輸出簡體）
    opencc::init(config.opencc.enabled, &config.opencc.config);

    // 托盤（雙擊開設定，右鍵：開啟設定 / 退出）
    let mut tray = match tray::spawn(quit.clone(), restart.clone(), config.model_dir()) {
        Ok(t) => Some(t),
        Err(e) => {
            log::error!("托盤初始化失敗: {}", e);
            None
        }
    };

    // 浮動視窗（[ui] enabled，預設關 = 純背景）
    let (mut ui, ui_handle) = match start_ui(&config, quit.clone()) {
        Some((ui, handle)) => (Some(ui), Some(handle)),
        None => (None, None),
    };
    set_progress(&ui, 30);

    // ASR
    let asr = match asr::AsrEngine::new(&config) {
        Ok(e) => e,
        Err(e) => {
            log::error!("ASR 初始化失敗: {:#}", e);
            stop_ui(&quit, ui_handle);
            if let Some(mut t) = tray.take() {
                t.shutdown();
            }
            return;
        }
    };
    set_progress(&ui, 70);

    // 糾錯 + 命令 + 鍵盤輸出
    let corrector = correct::CorrectionEngine::new(&config.model_dir());
    let hotwords = hotwords::HotwordCorrector::load(
        &config.hotwords_file(),
        config.hotwords.post_correct,
        config.hotwords.min_chars,
    );
    let cmd_engine = commands::CommandEngine::load(&config.commands_file());
    let keyboard = output::KeyboardOutput::new();
    set_progress(&ui, 85);

    // 熱鍵（低級鍵盤鈎子 / 輪詢）
    let (hk_tx, hk_rx) = crossbeam_channel::unbounded::<hotkey::HotkeyEvent>();
    if let Err(e) = hotkey::spawn_hotkey_thread(
        &config.hotkey.toggle,
        &config.hotkey.quit,
        hk_tx.clone(),
    ) {
        log::error!("熱鍵初始化失敗: {}", e);
    }
    drop(hk_tx);
    set_progress(&ui, 90);

    // 音訊採集
    let (audio_tx, audio_rx) = mpsc::channel::<Vec<f32>>();
    let acfg = config.audio.clone();
    let a_quit = quit.clone();
    let a_energy = ui.as_ref().map(|u| u.energy.clone());

    thread::spawn(move || {
        struct Cb {
            tx: mpsc::Sender<Vec<f32>>,
            quit: Arc<AtomicBool>,
            energy: Option<Arc<AtomicU8>>,
        }
        impl audio::AudioCallback for Cb {
            fn on_audio_data(&mut self, s: &[f32], _: u32) {
                if self.quit.load(Ordering::Relaxed) { return; }
                if let Some(e) = &self.energy {
                    let rms = audio::compute_energy(s);
                    e.store(((rms * 10.0).clamp(0.0, 1.0) * 255.0) as u8, Ordering::Relaxed);
                }
                let _ = self.tx.send(s.to_vec());
            }
        }
        let cap = audio::AudioCapture::new(acfg);
        if let Err(e) = cap.start(Cb { tx: audio_tx, quit: a_quit, energy: a_energy }) {
            log::error!("音訊初始化失敗: {}", e);
        }
        loop { thread::sleep(Duration::from_secs(3600)); }
    });

    // 就緒
    set_progress(&ui, 100);
    thread::sleep(Duration::from_millis(300));
    if let Some(ui) = &ui {
        ui.phase.store(1, Ordering::Relaxed);
    }
    let app_hotwords_enabled = hotwords.is_enabled();
    log::info!(
        "✅ 就緒 | 按住 {} 說話 | 模型: {} | 浮動視窗: {} | 簡繁轉換: {} | 數字轉換: {} | 熱詞後處理: {}",
        config.hotkey.toggle,
        if config.is_sense_voice() { "SenseVoice" } else { "Transducer" },
        if config.ui.enabled { "開" } else { "關" },
        if config.opencc.enabled { config.opencc.config.as_str() } else { "關（簡體）" },
        if config.numbers.enabled { config.numbers.mode.as_str() } else { "關" },
        if app_hotwords_enabled { "開" } else { "關" }
    );

    let mut app = App {
        asr,
        corrector,
        hotwords,
        cmd_engine,
        keyboard,
        numbers: config.numbers.clone(),
        ui: ui.take(),
        audio_rx,
        hk_rx,
        quit: quit.clone(),
    };
    app.run();

    let restart_requested = restart.load(Ordering::Relaxed);

    stop_ui(&quit, ui_handle);
    if let Some(mut t) = tray.take() {
        t.shutdown();
    }

    if restart_requested {
        relaunch();
    }
}

/// 重新啟動：清理完成後以相同路徑啟動新進程
fn relaunch() {
    let Ok(exe) = std::env::current_exe() else {
        log::error!("重新啟動失敗：找不到執行檔路徑");
        return;
    };
    match std::process::Command::new(&exe).spawn() {
        Ok(_) => log::info!("🔄 重新啟動: {}", exe.display()),
        Err(e) => log::error!("重新啟動失敗: {}", e),
    }
}

/// 依 [ui] enabled 建立波紋視窗與預覽視窗
fn start_ui(
    config: &config::AppConfig,
    quit: Arc<AtomicBool>,
) -> Option<(Ui, thread::JoinHandle<()>)> {
    if !config.ui.enabled {
        return None;
    }

    let state = ui::UiState::new(quit);
    let ui = Ui {
        phase: state.phase.clone(),
        progress: state.progress.clone(),
        energy: state.energy.clone(),
        flash: state.flash_frames.clone(),
        open_settings: state.open_settings.clone(),
        preview: preview::PreviewWindow::new(),
        model_dir: config.model_dir(),
    };
    state.set_phase_loading();
    state.set_progress(0);

    let handle = thread::spawn(move || ui::run_ui(state));
    Some((ui, handle))
}

fn set_progress(ui: &Option<Ui>, pct: u8) {
    if let Some(ui) = ui {
        ui.progress.store(pct.min(100), Ordering::Relaxed);
    }
}

/// 通知 UI 執行緒退出並等待結束
fn stop_ui(quit: &Arc<AtomicBool>, handle: Option<thread::JoinHandle<()>>) {
    quit.store(true, Ordering::Relaxed);
    if let Some(h) = handle {
        let _ = h.join();
    }
}

/// 無控制台，日誌寫入 exe 同目錄 voice_ime.log
fn init_logging() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let path = exe_dir.join("voice_ime.log");

    if let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        // simplelog 預設用 UTC，這裡改用系統本地時區
        let config = simplelog::ConfigBuilder::new()
            .set_time_offset_to_local()
            .map(|b| b.build())
            .unwrap_or_else(|b| b.build());

        let _ = simplelog::WriteLogger::init(
            simplelog::LevelFilter::Info,
            config,
            file,
        );
    }
}
