// build.rs — 把 assets/voice_ime.ico 編譯成 .res，再交給連結器併入 exe
//
// 只用 Windows SDK 的 rc.exe（不引入額外 crate）：
//   1. 在常見的 Windows Kits 目錄中尋找 x64 版 rc.exe
//   2. 產生 .rc（圖標 + 版本資訊）並編譯成 .res
//   3. 用 cargo:rustc-link-arg 把 .res 直接交給 link.exe
//
// 找不到 rc.exe 時只警告，不影響編譯（exe 只是沒有圖標）。

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/voice_ime.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=voice_ime.toml");

    // 建置時把設定範本複製到輸出目錄（target\\release、target\\debug），
    // 已存在則保留使用者修改過的版本。
    copy_sample_config();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Some(rc) = find_rc() else {
        println!("cargo:warning=找不到 rc.exe（Windows SDK），exe 將沒有圖標");
        return;
    };

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("assets").join("voice_ime.ico");
    if !icon.exists() {
        println!("cargo:warning=缺少 {}，exe 將沒有圖標", icon.display());
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("voice_ime.rc");
    let res_file = out_dir.join("voice_ime.res");

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let parts: Vec<&str> = version.split('.').collect();
    let (a, b, c) = (
        parts.first().and_then(|s| s.parse::<u16>().ok()).unwrap_or(0),
        parts.get(1).and_then(|s| s.parse::<u16>().ok()).unwrap_or(0),
        parts.get(2).and_then(|s| s.parse::<u16>().ok()).unwrap_or(0),
    );

    let rc_text = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "voice_ime"
      VALUE "FileDescription", "Voice IME"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "voice_ime"
      VALUE "OriginalFilename", "voice_ime.exe"
      VALUE "ProductName", "Voice IME"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "\\\\"),
        a = a,
        b = b,
        c = c,
        version = version,
    );

    if let Err(e) = std::fs::write(&rc_file, rc_text) {
        println!("cargo:warning=寫入 .rc 失敗：{e}");
        return;
    }

    let output = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .output();

    match output {
        Ok(o) if o.status.success() => {
            // .res 是 COFF 對象，直接交給連結器（靜態庫無符號會被 link.exe 丟棄）
            println!("cargo:rustc-link-arg={}", res_file.display());
        }
        Ok(o) => println!(
            "cargo:warning=rc.exe 失敗：{}",
            String::from_utf8_lossy(&o.stderr).trim()
        ),
        Err(e) => println!("cargo:warning=執行 rc.exe 失敗：{e}"),
    }
}

/// 依序尋找：PATH → Windows Kits 各版本 x64 → VS 內建 SDK
fn find_rc() -> Option<PathBuf> {
    if let Ok(paths) = std::env::var("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    for base in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        roots.push(PathBuf::from(base));
    }
    if let Ok(kit) = std::env::var("WindowsSdkVerBinPath") {
        roots.push(PathBuf::from(kit));
    }

    let mut best: Option<(Vec<u32>, PathBuf)> = None;
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let candidate = entry.path().join("x64").join("rc.exe");
            if !candidate.is_file() {
                continue;
            }
            let version: Vec<u32> = entry
                .file_name()
                .to_string_lossy()
                .split('.')
                .filter_map(|p| p.parse().ok())
                .collect();
            if best.as_ref().map(|(v, _)| version > *v).unwrap_or(true) {
                best = Some((version, candidate));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// 把 repo 的 voice_ime.toml 複製到 cargo 輸出目錄（target/release 等）
fn copy_sample_config() {
    let Ok(out_dir) = std::env::var("OUT_DIR") else { return };
    let out = PathBuf::from(out_dir);

    // OUT_DIR = <profile>/build/<pkg>-<hash>/out → 往上找 build 的上層
    let Some(profile_dir) = out
        .ancestors()
        .find(|p| p.ends_with("build"))
        .and_then(|p| p.parent())
    else {
        return;
    };

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("voice_ime.toml");
    let dst = profile_dir.join("voice_ime.toml");

    if dst.exists() || !src.exists() {
        return;
    }
    if let Err(e) = std::fs::copy(&src, &dst) {
        println!("cargo:warning=複製 voice_ime.toml 失敗：{e}");
    }
}
