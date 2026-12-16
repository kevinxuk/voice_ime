// src/tray.rs — 系統托盤（純 Win32，無可見視窗）
//
// 圖標：程式啟動時用 GDI 即時繪製（深色底 + 外框 + 白色「字」），
// 不依賴任何 .ico 資源檔。
// 選單：開啟設定 / 重新啟動 / 退出；雙擊圖標亦可開啟設定。

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// 托盤圖標的控制代碼（供主執行緒關閉時通知）
pub struct Tray {
    #[cfg(target_os = "windows")]
    hwnd: Arc<std::sync::atomic::AtomicIsize>,
    #[cfg(target_os = "windows")]
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "windows")]
impl Tray {
    /// 移除托盤圖標並結束托盤執行緒
    pub fn shutdown(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        let hwnd = self.hwnd.load(std::sync::atomic::Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// 啟動托盤（阻塞等待視窗建立完成）
#[cfg(target_os = "windows")]
pub fn spawn(
    quit: Arc<AtomicBool>,
    restart: Arc<AtomicBool>,
    model_dir: PathBuf,
) -> Result<Tray, String> {
    use std::sync::atomic::AtomicIsize;
    use std::sync::mpsc;
    use std::time::Duration;

    let hwnd = Arc::new(AtomicIsize::new(0));
    let hwnd_out = hwnd.clone();
    let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();

    let join = std::thread::spawn(move || unsafe {
        run_tray(quit, restart, model_dir, hwnd_out, init_tx);
    });

    match init_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Ok(())) => Ok(Tray { hwnd, join: Some(join) }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("托盤初始化逾時".to_string()),
    }
}

#[cfg(target_os = "windows")]
struct TrayState {
    quit: Arc<AtomicBool>,
    restart: Arc<AtomicBool>,
    model_dir: PathBuf,
    hicon: isize,
}

#[cfg(target_os = "windows")]
const WM_TRAYICON: u32 = 0x8000 + 1; // WM_APP + 1
#[cfg(target_os = "windows")]
const MENU_SETTINGS: u16 = 1;
#[cfg(target_os = "windows")]
const MENU_QUIT: u16 = 2;
#[cfg(target_os = "windows")]
const MENU_RESTART: u16 = 3;
#[cfg(target_os = "windows")]
const TRAY_UID: u32 = 1;

#[cfg(target_os = "windows")]
unsafe fn run_tray(
    quit: Arc<AtomicBool>,
    restart: Arc<AtomicBool>,
    model_dir: PathBuf,
    hwnd_out: Arc<std::sync::atomic::AtomicIsize>,
    init_tx: std::sync::mpsc::Sender<Result<(), String>>,
) {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    let hinstance = GetModuleHandleW(std::ptr::null());
    let class_name: Vec<u16> = "VoiceIME_Tray\0".encode_utf16().collect();

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(tray_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: 0,
        hCursor: 0,
        hbrBackground: 0,
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    RegisterClassW(&wc);

    let hwnd = CreateWindowExW(
        0,
        class_name.as_ptr(),
        class_name.as_ptr(),
        0, // 不帶 WS_VISIBLE：隱藏視窗，只收托盤訊息
        0, 0, 0, 0,
        0, 0, hinstance,
        std::ptr::null(),
    );
    if hwnd == 0 {
        let _ = init_tx.send(Err("托盤視窗建立失敗".to_string()));
        return;
    }

    let hicon = create_letter_icon();
    let state = Box::new(TrayState {
        quit,
        restart,
        model_dir,
        hicon,
    });
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    hwnd_out.store(hwnd, Ordering::SeqCst);

    // 加入托盤
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = hicon;
    set_tip(&mut nid.szTip, "語音輸入法｜按住熱鍵説話｜右鍵選單");

    let ok = Shell_NotifyIconW(NIM_ADD, &nid);
    if ok == 0 {
        log::error!("托盤圖標加入失敗（Explorer 未就緒？）");
    } else {
        log::info!("托盤已就緒（右鍵：設定 / 重新啟動 / 退出）");
    }

    let _ = init_tx.send(Ok(()));

    // 隱藏視窗訊息迴圈
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    // 移除圖標
    let mut del: NOTIFYICONDATAW = std::mem::zeroed();
    del.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    del.hWnd = hwnd;
    del.uID = TRAY_UID;
    Shell_NotifyIconW(NIM_DELETE, &del);

    hwnd_out.store(0, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
unsafe fn set_tip(tip: &mut [u16; 128], text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(126).collect();
    tip[..wide.len()].copy_from_slice(&wide);
    tip[wide.len()] = 0;
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn tray_wndproc(
    hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayState;

    match msg {
        WM_TRAYICON => {
            let event = (lparam as u32) & 0xFFFF;
            // 版本 0：lParam 直接是滑鼠訊息；版本 4：低字為滑鼠訊息
            match event {
                0x0205 | 0x007B => show_menu(hwnd), // WM_RBUTTONUP | WM_CONTEXTMENU
                0x0203 => {                          // WM_LBUTTONDBLCLK
                    if !state_ptr.is_null() {
                        crate::settings::open_settings(&(*state_ptr).model_dir);
                    }
                }
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u16;
            match id {
                MENU_SETTINGS => {
                    if !state_ptr.is_null() {
                        crate::settings::open_settings(&(*state_ptr).model_dir);
                    }
                }
                MENU_QUIT => {
                    if !state_ptr.is_null() {
                        (*state_ptr).quit.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                MENU_RESTART => {
                    if !state_ptr.is_null() {
                        // 先標記重啟，再由主執行緒在清理資源後啟動新進程
                        (*state_ptr).restart.store(true, std::sync::atomic::Ordering::Relaxed);
                        (*state_ptr).quit.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if !state_ptr.is_null() {
                DestroyIcon((*state_ptr).hicon);
                drop(Box::from_raw(state_ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(target_os = "windows")]
unsafe fn show_menu(hwnd: isize) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    let hmenu = CreatePopupMenu();
    if hmenu == 0 {
        return;
    }

    append_menu(hmenu, MENU_SETTINGS as usize, "開啟設定(&S)");
    append_menu(hmenu, MENU_RESTART as usize, "重新啟動(&R)");
    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
    append_menu(hmenu, MENU_QUIT as usize, "退出(&Q)");

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenu(
        hmenu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );

    DestroyMenu(hmenu);
    // 讓選單正確關閉
    PostMessageW(hwnd, WM_NULL, 0, 0);

    if cmd > 0 {
        PostMessageW(hwnd, WM_COMMAND, cmd as usize, 0);
    }
}

#[cfg(target_os = "windows")]
unsafe fn append_menu(hmenu: isize, id: usize, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{AppendMenuW, MF_STRING};
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    AppendMenuW(hmenu, MF_STRING, id, wide.as_ptr());
}

/// 用 GDI 繪製「字」圖標（深色圓角底 + 外框 + 白色字）
#[cfg(target_os = "windows")]
unsafe fn create_letter_icon() -> isize {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, GetSystemMetrics, ICONINFO, SM_CXSMICON,
    };

    let size = GetSystemMetrics(SM_CXSMICON).max(16);

    let hdc_screen = GetDC(0);
    let hdc = CreateCompatibleDC(hdc_screen);

    // 顏色位圖用 DIB section：GDI 繪製不會寫入 alpha，
    // 必須手動把 alpha 全設為 255，否則 32bpp 圖標會被當成完全透明。
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = -size; // 由上而下
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbm_color = CreateDIBSection(hdc_screen, &bi, DIB_RGB_COLORS, &mut bits, 0, 0);
    if hbm_color == 0 || bits.is_null() {
        ReleaseDC(0, hdc_screen);
        DeleteDC(hdc);
        return 0;
    }
    let old_bmp = SelectObject(hdc, hbm_color);

    // 背景
    let bg = CreateSolidBrush(rgb(24, 30, 44));
    let rc = RECT {
        left: 0,
        top: 0,
        right: size,
        bottom: size,
    };
    FillRect(hdc, &rc, bg);
    DeleteObject(bg as isize);

    // 外框
    let pen = CreatePen(PS_SOLID as i32, 1, rgb(110, 200, 255));
    let old_pen = SelectObject(hdc, pen as isize);
    let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    Rectangle(hdc, 1, 1, size - 1, size - 1);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    DeleteObject(pen as isize);

    // 「字」
    let face: Vec<u16> = "Microsoft JhengHei\0".encode_utf16().collect();
    let font_h = -((size as f32 * 0.76) as i32);
    let hfont = CreateFontW(
        font_h,
        0,
        0,
        0,
        FW_BOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        ANTIALIASED_QUALITY as u32,
        DEFAULT_PITCH as u32 | FF_DONTCARE as u32,
        face.as_ptr(),
    );
    let old_font = SelectObject(hdc, hfont as isize);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, rgb(238, 246, 255));

    let mut text: Vec<u16> = "字\0".encode_utf16().collect();
    let mut rc_text = RECT {
        left: 0,
        top: 0,
        right: size,
        bottom: size,
    };
    DrawTextW(
        hdc,
        text.as_mut_ptr(),
        1,
        &mut rc_text,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    SelectObject(hdc, old_font);
    DeleteObject(hfont as isize);

    // GDI 繪製不會寫 alpha；不補 255 的話 32bpp 圖標會整體透明（不可見）
    let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (size * size * 4) as usize);
    for px in pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }

    SelectObject(hdc, old_bmp);
    DeleteDC(hdc);
    ReleaseDC(0, hdc_screen);

    // 全部不透明
    let hbm_mask = CreateBitmap(size, size, 1, 1, std::ptr::null());
    let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = CreateIconIndirect(&info);

    DeleteObject(hbm_color as isize);
    DeleteObject(hbm_mask as isize);
    hicon
}

#[cfg(target_os = "windows")]
fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) // COLORREF = 0x00BBGGRR
}

// ═══ 非 Windows 平台：空實作（僅為保持 lib 可編譯） ═══

#[cfg(not(target_os = "windows"))]
impl Tray {
    pub fn shutdown(&mut self) {}
}

#[cfg(not(target_os = "windows"))]
pub fn spawn(
    _quit: Arc<AtomicBool>,
    _restart: Arc<AtomicBool>,
    _model_dir: PathBuf,
) -> Result<Tray, String> {
    Err("系統托盤僅支援 Windows".to_string())
}
