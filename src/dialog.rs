// src/dialog.rs — Win32 文字糾錯對話框（預覽期間按 Esc 彈出）
//
// 預填識別結果，使用者修改後按 Enter 確認 / Esc 取消。

#[cfg(target_os = "windows")]
pub fn show_correction_dialog(prefill: &str) -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    use std::sync::{Arc, Mutex};

    // 用靜態變數儲存 edit 控制項控制代碼和結果（WndProc 需要存取）
    static mut HEDIT: isize = 0;
    static mut DLG_RESULT: i32 = 0; // 0=pending, 1=ok, 2=cancel

    unsafe extern "system" fn dlg_wndproc(
        hwnd: isize, msg: u32, wparam: usize, lparam: isize,
    ) -> isize {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        match msg {
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as i32;
                let notify = ((wparam >> 16) & 0xFFFF) as i32;
                // BN_CLICKED = 0
                if id == 1 && notify == 0 { // 確認按鈕
                    DLG_RESULT = 1;
                    PostQuitMessage(0);
                    return 0;
                }
                if id == 2 && notify == 0 { // 取消按鈕
                    DLG_RESULT = 2;
                    PostQuitMessage(0);
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_KEYDOWN => {
                if wparam == 0x0D { // VK_RETURN
                    DLG_RESULT = 1;
                    PostQuitMessage(0);
                    return 0;
                }
                if wparam == 0x1B { // VK_ESCAPE
                    DLG_RESULT = 2;
                    PostQuitMessage(0);
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                DLG_RESULT = 2;
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    let result: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let result_clone = result.clone();
    let prefill_owned = prefill.to_string();

    let handle = std::thread::spawn(move || {
        unsafe {
            DLG_RESULT = 0;
            HEDIT = 0;

            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name: Vec<u16> = "VoiceIME_CorrDlg\0".encode_utf16().collect();

            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(dlg_wndproc),
                cbClsExtra: 0, cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: 0, hCursor: LoadCursorW(0, IDC_ARROW),
                hbrBackground: (COLOR_BTNFACE + 1) as isize,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let dlg_w = 420;
            let dlg_h = 110;
            let x = (screen_w - dlg_w) / 2;
            let y = 60;

            let title: Vec<u16> = "糾正識別結果 (Enter=確認, Esc=取消)\0".encode_utf16().collect();
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_VISIBLE | WS_CAPTION | WS_SYSMENU,
                x, y, dlg_w, dlg_h,
                0, 0, hinstance, std::ptr::null(),
            );
            if hwnd == 0 { return; }

            // Edit 控制項
            let edit_class: Vec<u16> = "EDIT\0".encode_utf16().collect();
            let edit_text: Vec<u16> = prefill_owned.encode_utf16().chain(Some(0)).collect();
            let hedit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                edit_class.as_ptr(),
                edit_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                10, 10, dlg_w - 20, 26,
                hwnd, 1001 as isize, hinstance, std::ptr::null(),
            );
            HEDIT = hedit;

            // 字體
            let font_name: Vec<u16> = "Microsoft JhengHei\0".encode_utf16().collect();
            let hfont = CreateFontW(
                -15, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0,
                DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32, font_name.as_ptr(),
            );
            SendMessageW(hedit, WM_SETFONT, hfont as usize, 1);
            SendMessageW(hedit, 0x00B1, 0, -1_isize); // EM_SETSEL 全選
            SetFocus(hedit);

            // 按鈕
            let btn_class: Vec<u16> = "BUTTON\0".encode_utf16().collect();
            let btn_ok: Vec<u16> = "確認(Enter)\0".encode_utf16().collect();
            let btn_cancel: Vec<u16> = "取消(Esc)\0".encode_utf16().collect();

            let btn_ok_h = CreateWindowExW(
                0, btn_class.as_ptr(), btn_ok.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                dlg_w - 220, 48, 100, 30,
                hwnd, 1 as isize, hinstance, std::ptr::null(),
            );
            let btn_cancel_h = CreateWindowExW(
                0, btn_class.as_ptr(), btn_cancel.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                dlg_w - 110, 48, 100, 30,
                hwnd, 2 as isize, hinstance, std::ptr::null(),
            );
            // 按鈕也設字體
            SendMessageW(btn_ok_h, WM_SETFONT, hfont as usize, 1);
            SendMessageW(btn_cancel_h, WM_SETFONT, hfont as usize, 1);

            // 消息循環
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                // 讓 Tab 鍵在控制項間切換
                if IsDialogMessageW(hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            // 讀取結果
            if DLG_RESULT == 1 {
                let mut buf = vec![0u16; 2048];
                let len = GetWindowTextW(hedit, buf.as_mut_ptr(), buf.len() as i32);
                let text = String::from_utf16_lossy(&buf[..len as usize]);
                *result_clone.lock().unwrap() = Some(text);
            }

            DestroyWindow(hwnd);
            DeleteObject(hfont as isize);
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
    });

    let _ = handle.join();
    let guard = result.lock().unwrap();
    guard.clone()
}

#[cfg(not(target_os = "windows"))]
pub fn show_correction_dialog(_prefill: &str) -> Option<String> {
    None
}
