// src/hotkey.rs — 全局熱鍵（按住説話 / 鬆開結束）
//
// 兩種實現：
// 1. 單鍵熱鍵（CapsLock / 右 Alt）：安裝 WH_KEYBOARD_LL 低級鍵盤鈎子，
//    在鈎子回調中「吞掉」該鍵（return 1），從而抑制 CapsLock 大小寫切換和
//    右 Alt 的選單/AltGr 行為；鈎子所在執行緒自帶 GetMessage/DispatchMessage
//    消息循環，不影響主執行緒。
// 2. 組合鍵（如 Ctrl+Alt+V）：GetAsyncKeyState 輪詢，不攔截按鍵。
//
// 另外始終有一個只讀的看門執行緒負責 Esc（取消錄音）與退出組合鍵。

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use crossbeam_channel::Sender;

#[derive(Debug, Clone, Copy)]
pub enum HotkeyEvent {
    /// 熱鍵按下 → 開始錄音
    KeyDown,
    /// 熱鍵鬆開 → 停止錄音並上屏
    KeyUp,
    /// Esc → 取消當前錄音
    EscPressed,
    /// 退出組合鍵 → 結束程式
    Quit,
}

const VK_CAPITAL: i32 = 0x14;
const VK_RMENU: i32 = 0xA5;
const VK_ESCAPE: i32 = 0x1B;

/// 解析後的熱鍵
#[derive(Clone)]
struct HotkeySpec {
    modifiers: Vec<i32>,
    main_vk: i32,
}

impl HotkeySpec {
    fn parse(s: &str) -> Result<Self, String> {
        let (modifiers, main_vk) = parse_hotkey(s)?;
        Ok(Self { modifiers, main_vk })
    }

    /// 是否為需要攔截系統行為的單鍵（CapsLock / 右 Alt）
    fn is_suppressible(&self) -> bool {
        self.modifiers.is_empty() && (self.main_vk == VK_CAPITAL || self.main_vk == VK_RMENU)
    }

    #[cfg(target_os = "windows")]
    fn pressed(&self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        unsafe {
            self.modifiers.iter().all(|&vk| GetAsyncKeyState(vk) < 0)
                && GetAsyncKeyState(self.main_vk) < 0
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn pressed(&self) -> bool {
        false
    }
}

/// 解析熱鍵字串為（修飾鍵列表, 主鍵虛擬鍵碼）
/// "Ctrl+Alt+V" → (vec![VK_CONTROL, VK_MENU], VK_V)
fn parse_hotkey(s: &str) -> Result<(Vec<i32>, i32), String> {
    let mut modifiers: Vec<i32> = Vec::new();
    let mut main_vk: Option<i32> = None;

    for part in s.split('+') {
        let p = part.trim().to_lowercase();
        match p.as_str() {
            "ctrl" | "control" => modifiers.push(0x11),       // VK_CONTROL
            "alt" => modifiers.push(0x12),                    // VK_MENU
            "shift" => modifiers.push(0x10),                  // VK_SHIFT
            "win" | "meta" | "super" => modifiers.push(0x5B), // VK_LWIN
            "" => {}
            other => {
                if main_vk.is_some() {
                    return Err(format!("多個主鍵: {}", s));
                }
                main_vk = Some(parse_vk(other)?);
            }
        }
    }

    match main_vk {
        Some(vk) => Ok((modifiers, vk)),
        None => Err(format!("缺少主鍵: {}", s)),
    }
}

fn parse_vk(s: &str) -> Result<i32, String> {
    let lower = s.to_lowercase();
    if lower.chars().count() == 1 {
        let ch = lower.chars().next().unwrap();
        if ch.is_ascii_alphabetic() {
            return Ok(0x41 + (ch.to_ascii_uppercase() as i32 - 'A' as i32));
        }
        if ch.is_ascii_digit() {
            return Ok(0x30 + (ch as i32 - '0' as i32));
        }
    }
    match lower.as_str() {
        // 單鍵熱鍵（不區分左右）
        "capslock" | "caps" => Ok(VK_CAPITAL),
        "ralt" | "rightalt" | "right_alt" | "alt_r" | "altright" => Ok(VK_RMENU),
        "lalt" | "leftalt" | "left_alt" | "alt_l" => Ok(0xA4),
        "rctrl" | "rightctrl" | "right_ctrl" | "ctrl_r" => Ok(0xA3),
        "lctrl" | "leftctrl" | "left_ctrl" | "ctrl_l" => Ok(0xA2),
        "f1" => Ok(0x70), "f2" => Ok(0x71), "f3" => Ok(0x72), "f4" => Ok(0x73),
        "f5" => Ok(0x74), "f6" => Ok(0x75), "f7" => Ok(0x76), "f8" => Ok(0x77),
        "f9" => Ok(0x78), "f10" => Ok(0x79), "f11" => Ok(0x7A), "f12" => Ok(0x7B),
        "space" => Ok(0x20), "enter" | "return" => Ok(0x0D),
        "tab" => Ok(0x09), "escape" | "esc" => Ok(0x1B),
        _ => Err(format!("未知按鍵: {}", s)),
    }
}

/// 啟動熱鍵監聽（按住/鬆開）
pub fn spawn_hotkey_thread(
    toggle: &str,
    quit_hotkey: &str,
    tx: Sender<HotkeyEvent>,
) -> Result<(), String> {
    let spec = HotkeySpec::parse(toggle)?;

    if spec.is_suppressible() {
        spawn_hook_thread(spec.main_vk, tx.clone())?;
    } else {
        spawn_poll_thread(spec.clone(), tx.clone());
    }

    // 退出組合鍵（只讀輪詢，不攔截）
    let quit = quit_hotkey.trim();
    if !quit.is_empty() {
        let quit_spec = HotkeySpec::parse(quit)?;
        if quit_spec.main_vk == spec.main_vk && quit_spec.modifiers == spec.modifiers {
            log::warn!("退出熱鍵與錄音熱鍵相同，已忽略退出熱鍵");
        } else {
            spawn_quit_thread(quit_spec, tx.clone());
        }
    }

    log::info!("熱鍵就緒: 按住 {} 錄音 | 退出: {}", toggle, if quit.is_empty() { "禁用" } else { quit });
    Ok(())
}

// ═══════════════════════════════════════════
//  組合鍵輪詢
// ═══════════════════════════════════════════

fn spawn_poll_thread(spec: HotkeySpec, tx: Sender<HotkeyEvent>) {
    thread::spawn(move || {
        let mut was_pressed = false;
        let mut was_esc = false;

        loop {
            let pressed = spec.pressed();
            if pressed && !was_pressed {
                let _ = tx.send(HotkeyEvent::KeyDown);
            }
            if !pressed && was_pressed {
                let _ = tx.send(HotkeyEvent::KeyUp);
            }
            was_pressed = pressed;

            // Esc 只在組合鍵模式下輪詢（鈎子模式由鈎子執行緒處理）
            let esc = key_down(VK_ESCAPE);
            if esc && !was_esc {
                let _ = tx.send(HotkeyEvent::EscPressed);
            }
            was_esc = esc;

            thread::sleep(Duration::from_millis(20));
        }
    });
}

fn spawn_quit_thread(spec: HotkeySpec, tx: Sender<HotkeyEvent>) {
    thread::spawn(move || {
        let mut was_pressed = false;
        loop {
            let pressed = spec.pressed();
            if pressed && !was_pressed {
                let _ = tx.send(HotkeyEvent::Quit);
            }
            was_pressed = pressed;
            thread::sleep(Duration::from_millis(50));
        }
    });
}

#[cfg(target_os = "windows")]
fn key_down(vk: i32) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { GetAsyncKeyState(vk) < 0 }
}

#[cfg(not(target_os = "windows"))]
fn key_down(_vk: i32) -> bool {
    false
}

// ═══════════════════════════════════════════
//  WH_KEYBOARD_LL 低級鍵盤鈎子（CapsLock / 右 Alt）
// ═══════════════════════════════════════════

/// 鈎子執行緒 → 主執行緒的事件通道
static HOOK_TX: OnceLock<Sender<HotkeyEvent>> = OnceLock::new();
/// 要攔截的虛擬鍵碼
static HOOK_VK: AtomicI32 = AtomicI32::new(0);
/// 當前是否處於按下狀態（用於過濾自動重複）
static HOOK_DOWN: AtomicBool = AtomicBool::new(false);
/// 本次按下是否被鈎子吞掉（保證 keyup 與 keydown 配對）
static HOOK_SUPPRESSED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
unsafe extern "system" fn hook_proc(code: i32, wparam: usize, lparam: isize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    if code < 0 {
        return CallNextHookEx(0, code, wparam, lparam);
    }

    let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
    let msg = wparam as u32;
    let vk = kb.vkCode as i32;
    let injected = kb.flags & 0x10 != 0; // LLKHF_INJECTED

    // Esc：只觀察、不攔截（忽略模擬按鍵）
    if vk == VK_ESCAPE && !injected && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        if let Some(tx) = HOOK_TX.get() {
            let _ = tx.send(HotkeyEvent::EscPressed);
        }
        return CallNextHookEx(0, code, wparam, lparam);
    }

    if vk != HOOK_VK.load(Ordering::SeqCst) {
        return CallNextHookEx(0, code, wparam, lparam);
    }

    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

    if is_down {
        // 右 Alt 與 Ctrl/Shift/Win 同按 = AltGr，放行，不當熱鍵
        if vk == VK_RMENU && other_modifiers_down() {
            HOOK_SUPPRESSED.store(false, Ordering::SeqCst);
            return CallNextHookEx(0, code, wparam, lparam);
        }

        if !HOOK_DOWN.swap(true, Ordering::SeqCst) {
            if let Some(tx) = HOOK_TX.get() {
                let _ = tx.send(HotkeyEvent::KeyDown);
            }
        }
        HOOK_SUPPRESSED.store(true, Ordering::SeqCst);
        return 1; // 吞掉：CapsLock 不切換大小寫，右 Alt 不激活選單
    }

    if is_up {
        let suppressed = HOOK_SUPPRESSED.swap(false, Ordering::SeqCst);
        if suppressed {
            if HOOK_DOWN.swap(false, Ordering::SeqCst) {
                if let Some(tx) = HOOK_TX.get() {
                    let _ = tx.send(HotkeyEvent::KeyUp);
                }
            }
            return 1;
        }
    }

    CallNextHookEx(0, code, wparam, lparam)
}

#[cfg(target_os = "windows")]
unsafe fn other_modifiers_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let ctrl = GetAsyncKeyState(0x11) < 0;
    let shift = GetAsyncKeyState(0x10) < 0;
    let win = GetAsyncKeyState(0x5B) < 0 || GetAsyncKeyState(0x5C) < 0;
    ctrl || shift || win
}

#[cfg(target_os = "windows")]
fn spawn_hook_thread(vk: i32, tx: Sender<HotkeyEvent>) -> Result<(), String> {
    use std::sync::mpsc;

    let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();

    let _ = HOOK_TX.set(tx);
    HOOK_VK.store(vk, Ordering::SeqCst);

    thread::spawn(move || unsafe {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        let hinstance = GetModuleHandleW(std::ptr::null());
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hinstance, 0);
        if hook == 0 {
            let err = GetLastError();
            log::error!("低級鍵盤鈎子安裝失敗 (GetLastError={})", err);
            let _ = init_tx.send(Err(format!("鍵盤鈎子安裝失敗 (err={})", err)));
            return;
        }

        log::info!("低級鍵盤鈎子已安裝: VK=0x{:02X}", vk);
        let _ = init_tx.send(Ok(()));

        // 低級鈎子要求安裝執行緒持續抽消息
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        UnhookWindowsHookEx(hook);
    });

    match init_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => result,
        Err(_) => Err("鍵盤鈎子安裝超時".to_string()),
    }
}

#[cfg(not(target_os = "windows"))]
fn spawn_hook_thread(_vk: i32, _tx: Sender<HotkeyEvent>) -> Result<(), String> {
    Err("當前平台不支援鍵盤鈎子".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hotkey_ctrl_alt_v() {
        let (mods, vk) = parse_hotkey("Ctrl+Alt+V").unwrap();
        assert_eq!(mods, vec![0x11, 0x12]); // VK_CONTROL, VK_MENU
        assert_eq!(vk, 0x56); // V
    }

    #[test]
    fn test_parse_hotkey_capslock() {
        let spec = HotkeySpec::parse("CapsLock").unwrap();
        assert!(spec.modifiers.is_empty());
        assert_eq!(spec.main_vk, VK_CAPITAL);
        assert!(spec.is_suppressible());
    }

    #[test]
    fn test_parse_hotkey_right_alt() {
        let spec = HotkeySpec::parse("RightAlt").unwrap();
        assert_eq!(spec.main_vk, VK_RMENU);
        assert!(spec.is_suppressible());
    }

    #[test]
    fn test_parse_hotkey_f1() {
        let (mods, vk) = parse_hotkey("F1").unwrap();
        assert!(mods.is_empty());
        assert_eq!(vk, 0x70);
    }

    #[test]
    fn test_parse_hotkey_shift_a() {
        let (mods, vk) = parse_hotkey("Shift+A").unwrap();
        assert_eq!(mods, vec![0x10]); // VK_SHIFT
        assert_eq!(vk, 0x41); // A
    }

    #[test]
    fn test_parse_hotkey_no_main_key() {
        assert!(parse_hotkey("Ctrl+Alt").is_err());
    }
}
