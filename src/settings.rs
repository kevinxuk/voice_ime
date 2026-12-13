// src/settings.rs — 設定介面（HTML頁面 + 微型 HTTP 伺服器）
//
// 點按"設定"後:
// 1. 啟動本地 HTTP 伺服器（端口 17630）
// 2. 生成 HTML 設定頁面
// 3. 用系統瀏覽器打開 http://127.0.0.1:17630
// 4. 用戶編輯配置後點儲存，HTTP POST 接收並寫入檔案
// 5. 儲存完成頁面提示"已儲存，重啟生效"

use std::io::{Read, Write, BufRead, BufReader};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

const PORT: u16 = 17630;

/// 啟動設定伺服器（非阻塞，在獨立執行緒運行）
pub fn open_settings(model_dir: &Path) {
    let model_dir = model_dir.to_path_buf();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    thread::spawn(move || {
        if let Err(e) = run_settings_server(&exe_dir, &model_dir) {
            log::error!("設定伺服器錯誤: {}", e);
        }
    });

    // 打開瀏覽器
    let url = format!("http://127.0.0.1:{}", PORT);
    log::info!("打開設定頁面: {}", url);
    let _ = std::process::Command::new("cmd")
        .args(["/c", "start", "", &url])
        .spawn();
}

fn run_settings_server(exe_dir: &Path, model_dir: &Path) -> anyhow::Result<()> {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", PORT))?;
    listener.set_nonblocking(false)?;
    log::info!("設定伺服器啟動: 127.0.0.1:{}", PORT);

    // 只服務前幾個請求，用完自動關閉（防止端口泄露）
    let mut request_count = 0;
    let max_requests = 20;

    for stream in listener.incoming() {
        if request_count >= max_requests { break; }
        request_count += 1;

        let mut stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };

        let mut reader = BufReader::new(stream.try_clone()?);
        let mut request_line = String::new();
        reader.read_line(&mut request_line)?;

        // 讀取 headers
        let mut content_length: usize = 0;
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            if line.trim().is_empty() { break; }
            if line.to_lowercase().starts_with("content-length:") {
                content_length = line.split(':').nth(1)
                    .unwrap_or("0").trim().parse().unwrap_or(0);
            }
            headers.push_str(&line);
        }

        if request_line.starts_with("GET / ") || request_line.starts_with("GET /index") {
            // 返回設定頁面
            let html = generate_settings_html(exe_dir, model_dir);
            let body_bytes = html.as_bytes();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body_bytes.len()
            );
            stream.write_all(header.as_bytes())?;
            stream.write_all(body_bytes)?;
        } else if request_line.starts_with("POST /save") {
            // 讀取 body
            let mut body = vec![0u8; content_length];
            reader.read_exact(&mut body)?;
            let body_str = String::from_utf8_lossy(&body);

            // 解析 form data
            let result = handle_save(exe_dir, model_dir, &body_str);
            let msg = if result.is_ok() { "儲存成功！重啟程式後生效。" } else { "儲存失敗，請檢查檔案權限。" };
            let html = format!(r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Voice IME</title></head>
<body style="font-family:sans-serif;text-align:center;padding:60px;background:#1a1a2e;color:#eee">
<h2>{}</h2><p><a href="/" style="color:#4fc3f7">返回設定</a></p>
</body></html>"#, msg);
            let body_bytes = html.as_bytes();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body_bytes.len()
            );
            stream.write_all(header.as_bytes())?;
            stream.write_all(body_bytes)?;
        } else {
            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
            stream.write_all(response.as_bytes())?;
        }
    }

    log::info!("設定伺服器已關閉");
    Ok(())
}

fn handle_save(exe_dir: &Path, model_dir: &Path, body: &str) -> anyhow::Result<()> {
    // URL-decode form data
    let params = parse_form(body);

    // 儲存 voice_ime.toml
    if let Some(toml_content) = params.get("config_toml") {
        let decoded = url_decode(toml_content);
        std::fs::write(exe_dir.join("voice_ime.toml"), decoded)?;
        log::info!("已儲存 voice_ime.toml");
    }

    // 儲存 hotwords.txt
    if let Some(hw) = params.get("hotwords") {
        let decoded = url_decode(hw);
        std::fs::write(model_dir.join("hotwords.txt"), decoded)?;
        log::info!("已儲存 hotwords.txt");
    }

    // 儲存 corrections.txt
    if let Some(corr) = params.get("corrections") {
        let decoded = url_decode(corr);
        std::fs::write(model_dir.join("corrections.txt"), decoded)?;
        log::info!("已儲存 corrections.txt");
    }

    // 儲存 commands.toml
    if let Some(cmds) = params.get("commands") {
        let decoded = url_decode(cmds);
        std::fs::write(model_dir.join("commands.toml"), decoded)?;
        log::info!("已儲存 commands.toml");
    }

    Ok(())
}

fn generate_settings_html(exe_dir: &Path, model_dir: &Path) -> String {
    // 讀取當前配置內容（去除 BOM）
    let config_toml = read_file_utf8(&exe_dir.join("voice_ime.toml"))
        .unwrap_or_else(|| default_config_toml());
    let hotwords = read_file_utf8(&model_dir.join("hotwords.txt"))
        .unwrap_or_default();
    let corrections = read_file_utf8(&model_dir.join("corrections.txt"))
        .unwrap_or_default();
    let commands = read_file_utf8(&model_dir.join("commands.toml"))
        .unwrap_or_default();

    format!(r#"<!DOCTYPE html>
<html lang="zh-HK">
<head>
<meta charset="utf-8">
<title>Voice IME 設定</title>
<style>
* {{ margin:0; padding:0; box-sizing:border-box; }}
body {{ font-family: -apple-system, "Microsoft JhengHei", "Microsoft YaHei", sans-serif; background:#0d1117; color:#c9d1d9; padding:20px; }}
h1 {{ color:#58a6ff; margin-bottom:20px; font-size:22px; }}
h2 {{ color:#79c0ff; margin:20px 0 10px; font-size:16px; border-bottom:1px solid #21262d; padding-bottom:6px; }}
.tab-bar {{ display:flex; gap:2px; margin-bottom:15px; }}
.tab {{ padding:8px 16px; background:#161b22; border:1px solid #30363d; cursor:pointer; color:#8b949e; border-radius:6px 6px 0 0; }}
.tab.active {{ background:#0d1117; color:#58a6ff; border-bottom-color:#0d1117; }}
.panel {{ display:none; }}
.panel.active {{ display:block; }}
textarea {{ width:100%; min-height:200px; background:#161b22; color:#c9d1d9; border:1px solid #30363d; padding:10px; font-family:monospace; font-size:13px; border-radius:6px; resize:vertical; }}
label {{ display:block; margin:8px 0 4px; color:#8b949e; font-size:13px; }}
input[type=text],input[type=number] {{ width:100%; padding:6px 10px; background:#161b22; color:#c9d1d9; border:1px solid #30363d; border-radius:4px; font-size:14px; }}
.btn {{ display:inline-block; padding:8px 20px; background:#238636; color:#fff; border:none; border-radius:6px; cursor:pointer; font-size:14px; margin-top:15px; }}
.btn:hover {{ background:#2ea043; }}
.note {{ color:#8b949e; font-size:12px; margin-top:4px; }}
.row {{ display:grid; grid-template-columns:1fr 1fr; gap:12px; }}
</style>
</head>
<body>
<h1>Voice IME 設定</h1>

<div class="tab-bar">
  <div class="tab active" onclick="switchTab('general')">基本設定</div>
  <div class="tab" onclick="switchTab('hotwords')">熱詞</div>
  <div class="tab" onclick="switchTab('corrections')">糾錯對照</div>
  <div class="tab" onclick="switchTab('commands')">語音命令</div>
</div>

<form method="POST" action="/save">

<div id="panel-general" class="panel active">
<h2>基本設定 (voice_ime.toml)</h2>
<p class="note">修改後儲存，重啟程式生效。</p>
<textarea name="config_toml" rows="16">{config_toml}</textarea>
</div>

<div id="panel-hotwords" class="panel">
<h2>熱詞表 (hotwords.txt)</h2>
<p class="note">每行一個詞，可加空格＋權重（例：編程 6.0）。transducer 模式直接用於解碼加分；SenseVoice 模式改以「同音糾正」後處理，開關在 voice_ime.toml 的 [hotwords] post_correct。</p>
<textarea name="hotwords" rows="20">{hotwords}</textarea>
</div>

<div id="panel-corrections" class="panel">
<h2>糾錯對照 (corrections.txt)</h2>
<p class="note">格式：錯誤詞→正確詞。識別結果會自動替換。# 開頭為註釋。</p>
<textarea name="corrections" rows="20">{corrections}</textarea>
</div>

<div id="panel-commands" class="panel">
<h2>語音命令 (commands.toml)</h2>
<p class="note">TOML 格式。triggers=觸發詞列表，action=動作類型，target=參數。</p>
<textarea name="commands" rows="20">{commands}</textarea>
</div>

<button type="submit" class="btn">儲存所有設定</button>
</form>

<script>
function switchTab(name) {{
  document.querySelectorAll('.panel').forEach(p => p.classList.remove('active'));
  document.querySelectorAll('.tab').forEach(t => t.classList.remove('active'));
  document.getElementById('panel-' + name).classList.add('active');
  event.target.classList.add('active');
}}
</script>
</body>
</html>"#,
        config_toml = html_escape(&config_toml),
        hotwords = html_escape(&hotwords),
        corrections = html_escape(&corrections),
        commands = html_escape(&commands),
    )
}

fn default_config_toml() -> String {
    crate::config::DEFAULT_TOML.to_string()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
     .replace('<', "&lt;")
     .replace('>', "&gt;")
     .replace('"', "&quot;")
}

/// 讀取檔案為 UTF-8 字串，自動去除 BOM
fn read_file_utf8(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    // 去除 UTF-8 BOM (EF BB BF)
    let content = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        &bytes
    };
    Some(String::from_utf8_lossy(content).to_string())
}

fn parse_form(body: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in body.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(k.to_string(), v.to_string());
        }
    }
    map
}

fn url_decode(s: &str) -> String {
    // 先將 %XX 轉為原始字節，+ 轉為空格
    let mut bytes: Vec<u8> = Vec::with_capacity(s.len());
    let mut chars = s.as_bytes().iter();

    while let Some(&b) = chars.next() {
        match b {
            b'%' => {
                let h1 = chars.next().copied().unwrap_or(0);
                let h2 = chars.next().copied().unwrap_or(0);
                let hex = [h1, h2];
                if let Ok(val) = u8::from_str_radix(
                    std::str::from_utf8(&hex).unwrap_or("00"), 16
                ) {
                    bytes.push(val);
                } else {
                    bytes.push(b'%');
                    bytes.push(h1);
                    bytes.push(h2);
                }
            }
            b'+' => bytes.push(b' '),
            _ => bytes.push(b),
        }
    }

    // 字節序列按 UTF-8 解碼（正確處理中文）
    String::from_utf8(bytes).unwrap_or_else(|e| {
        String::from_utf8_lossy(e.as_bytes()).to_string()
    })
}