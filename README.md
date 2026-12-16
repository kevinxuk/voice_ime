# Voice IME — 離線語音輸入法（香港繁體）

以 **Rust + sherpa-onnx** 打造的 Windows 語音輸入工具：按住熱鍵說話，放開即上屏。
全程在本機 CPU 完成，不需要網絡、不需要帳號。

## 功能

- **長按即說** — 按住 `CapsLock` 或右 `Alt` 錄音，放開立即辨識（已抑制 CapsLock 切換與右 Alt 選單）
- **純背景執行** — 無 Console、無主視窗；托盤顯示「字」圖標
- **即時上屏** — 辨識完成直接輸入到目前游標位置
- **浮動視窗（可選）** — 錄音波紋 + 文字預覽，錄音中按 `Esc` 可取消；預設關閉（純背景）
- **離線簡轉繁（可選）** — 內嵌 OpenCC 詞典，支援 S2HK 香港繁體
- **數字轉阿拉伯數字** — 說「三百五十元」輸出 `350元`（預設開啟）
- **英文縮寫修復** — `H T M L` → `HTML`、`HK PL` → `HKPL`
- **雙模型** — Transducer（串流、支援熱詞）／ SenseVoice（較準、自帶標點）
- **自動糾錯與自學習** — 熱詞 + 同音詞 + bigram 頻率，邊用邊學
- **語音命令** — 說出關鍵詞執行動作（開啟程式、網址、按鍵）
- **設定頁** — 托盤右鍵 →「開啟設定」，瀏覽器內編輯設定與資料檔

## 系統需求

- Windows 10 / 11 x86_64
- 麥克風
- 模型檔案（見下節），約 400MB～1GB

## 快速開始

### 1. 下載模型

**Transducer（預設，支援熱詞）**

| 下載 | 說明 |
|------|------|
| [GitHub (tar.bz2)](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20.tar.bz2) | 中英雙語串流模型，~370MB |
| [HuggingFace 鏡像](https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20) | 備用 |

解壓到 `models/`，需要以下三個檔案：

```
models/
├── encoder-epoch-99-avg-1.int8.onnx
├── decoder-epoch-99-avg-1.onnx
├── joiner-epoch-99-avg-1.int8.onnx
└── tokens.txt
```

**SenseVoice（可選，較準、自帶標點）**

| 下載 | 說明 |
|------|------|
| [GitHub (int8)](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17-int8.tar.bz2) | 中英日韓粵，~250MB |
| [GitHub (完整)](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17.tar.bz2) | 精度較高、檔案較大 |

模型檔改名為 `models/sense_voice_model.int8.onnx`，詞表改名為
`models/sense_voice_tokens.txt`（注意不要覆蓋 Transducer 的 `tokens.txt`），
再把設定改成 `model_type = "sense_voice"`。

### 2. 執行

```
voice_ime.exe
```

首次啟動會在 exe 同目錄產生 `voice_ime.toml`（帶註解的設定範本）與
`voice_ime.log`（日誌）。托盤出現「字」圖標即代表就緒。

## 熱鍵

| 操作 | 預設 | 說明 |
|------|------|------|
| 按住說話 | 右 `Alt` | 可改為 `CapsLock`、`Ctrl+Alt+V` 等 |
| 取消錄音 | `Esc` | 錄音中按下即丟棄本次語音 |
| 退出程式 | `Ctrl+Alt+Q` | 留空可停用（仍可用托盤退出） |

> `CapsLock`／右 `Alt` 由低階鍵盤鉤子攔截，不會觸發原本的系統行為；
> `AltGr`（左 Alt + Ctrl）不受影響。

## 托盤

- **雙擊圖標**：開啟設定頁
- **右鍵 → 開啟設定**：同設定頁（瀏覽器介面）
- **右鍵 → 重新啟動**：結束後自動重開（套用修改後的設定）
- **右鍵 → 退出**：結束程式

Windows 11 預設把新圖標收進「^」溢出區，可拖到工作列常駐。

## 設定：voice_ime.toml

只列出常用的幾個參數，其餘沿用預設值；缺少任何區段都不會出錯。

```toml
[hotkey]
toggle = "RightAlt"      # 按住說話：RightAlt / CapsLock / Ctrl+Alt+V
quit = "Ctrl+Alt+Q"      # 退出組合鍵，留空 = 停用

[ui]
enabled = false          # true = 浮動視窗；false = 純後台（預設）

[opencc]
enabled = false          # true = 簡轉香港繁體；false = 保留簡體
config = "s2hk"          # s2hk / s2t / s2tw / s2twp

[numbers]
enabled = true           # 中文數字 → 阿拉伯數字（預設開）
mode = "smart"           # smart = 只轉明確數字；always = 全部轉
percent = true           # 百分之三十 → 30%
decimal = true           # 三點五 → 3.5

[asr]
n_threads = 4            # CPU 執行緒數
model_type = "transducer" # transducer（熱詞）/ sense_voice（較準）
```

**讀不到 `voice_ime.toml` 時的預設**：浮動視窗**關**（純背景）、簡繁轉換**關**（輸出簡體）、數字轉換**開**（阿拉伯數字）。

### 參數速查

| 參數 | 預設 | 說明 |
|------|------|------|
| `hotkey.toggle` | `RightAlt` | 按住錄音的鍵 |
| `hotkey.quit` | `Ctrl+Alt+Q` | 退出組合鍵，空字串停用 |
| `ui.enabled` | `false` | 是否顯示波紋與文字預覽（預設純背景） |
| `opencc.enabled` | `false` | 是否簡轉繁 |
| `opencc.config` | `s2hk` | OpenCC 轉換配置 |
| `numbers.enabled` | `true` | 中文數字轉阿拉伯數字（預設開） |
| `numbers.mode` | `smart` | `smart` 只轉明確數字；`always` 全轉 |
| `numbers.percent` | `true` | `百分之三十` → `30%` |
| `numbers.decimal` | `true` | `三點五` → `3.5` |
| `asr.n_threads` | `4` | 解碼執行緒數 |
| `asr.model_type` | `transducer` | `transducer` 或 `sense_voice` |

其餘進階參數（`[audio]` 取樣率、VAD 門檻等）可參考 `src/config.rs`。

## 簡繁轉換

- 純 Rust 實作（`zhhz`），OpenCC 詞典在編譯期內嵌，不需要系統 OpenCC 或額外資料檔
- 預設 `s2hk`（香港繁體標準），亦可選 `s2t`、`s2tw`、`s2twp`
- 熱詞表以繁體保存，產生 BPE 前會自動轉回簡體，以配合模型詞表

## 中文數字轉換（預設開啟）

辨識結果裡的中文數字會轉成阿拉伯數字：

| 說出 | 輸出 |
|------|------|
| 三百五十元 | `350元` |
| 二零二六年 | `2026年` |
| 一千零五 | `1005` |
| 三點五 | `3.5` |
| 百分之三十 | `30%` |
| 兩隻 | `2隻` |

`smart` 模式（預設）只轉換明確的數字：含單位（十百千萬億）、兩個字以上的數字段、
或單一數字加量詞。所以「一起」「一定」「十分好」「百姓」保持原樣；
要連這些都轉，把 `mode` 改成 `"always"`。

## 英文縮寫修復

字元級模型會把英文縮寫切成單字母並插入空格。程式會把連續 ≥2 個
「1～3 個大寫字母」的片段合併，但保留 `OK GO`、`US UK`、`CSS JS`
這類正常詞組。

## 資料檔（models/）

| 檔案 | 用途 |
|------|------|
| `tokens.txt` | Transducer 詞表（模型自帶，勿修改） |
| `sense_voice_tokens.txt` | SenseVoice 詞表（模型自帶，勿修改） |
| `hotwords.txt` | 熱詞，提高專有名詞辨識率 |
| `corrections.txt` | 錯字修正表（優先於統計） |
| `homophones.txt` | 同音詞消歧 |
| `auto_corrections.txt` | 自動學習結果 |
| `bigram.bin` | 語言模型統計（自動更新） |
| `commands.toml` | 語音命令 |

## 目錄結構

```
src/
├── main.rs         主流程與狀態機
├── config.rs       設定載入與預設值
├── asr.rs          sherpa-onnx 封裝（雙模型、熱詞 BPE）
├── audio.rs        麥克風擷取
├── hotkey.rs       全域熱鍵（LL 鉤子 + 輪詢）
├── opencc.rs       簡繁轉換單例
├── numbers.rs      中文數字 → 阿拉伯數字
├── normalize.rs    英文縮寫空格修復
├── correct.rs      糾錯與自學習
├── bigram.rs       統計語言模型
├── punctuation.rs  標點補全
├── commands.rs     語音命令
├── output.rs       鍵盤輸出
├── preview.rs      文字預覽視窗
├── ui.rs           波紋視窗
├── tray.rs         系統托盤
├── dialog.rs       Esc 糾錯對話框
└── settings.rs     設定頁（本機 HTTP）
assets/voice_ime.ico  exe 圖標
build.rs              以 rc.exe 嵌入圖標與版本資訊
models/               模型與資料檔
```

## 建置

```powershell
cargo build --release
# 產物：target\release\voice_ime.exe
```

- 需要 Rust 1.75+（MSVC 工具鏈）與 Windows SDK（`build.rs` 會自動尋找 `rc.exe`）
- Release 設定：`opt-level = "z"`、LTO、strip、`panic = "abort"`
- 執行檔為 GUI 子系統，不會開 Console；日誌寫入 exe 同目錄 `voice_ime.log`
