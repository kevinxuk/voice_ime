// src/hotwords.rs — 熱詞後處理（同音糾正）
//
// 背景：sherpa-onnx 只有 transducer 模型支援解碼期熱詞，SenseVoice 等模型沒有。
// 這裡在辨識結果上補一層「拼音比對 → 換回熱詞」：
//
//   1. 讀 hotwords.txt（每行 `詞 [權重]`，# 為註釋）
//   2. 只保留漢字詞，算出每字的無聲調拼音
//   3. 掃描辨識結果，滑窗拼音全等且並非已正確 → 換成熱詞原文
//   4. 2 字詞要求至少 1 字相同，避免「城市/程式」這類過度糾正
//   5. 含 ASCII 的熱詞（如 ChatGPT）用不分大小寫的字面替換
//
// 熱詞表可能是繁體，比對前會先轉成簡體，與模型的簡體輸出對齊。

use std::path::Path;

use pinyin::ToPinyin;

use crate::opencc;

/// 一個漢字熱詞
struct Entry {
    /// 輸出用（熱詞原樣，可為繁體）
    output: String,
    /// 比對用逐字（簡體）
    chars: Vec<char>,
    /// 每字的無聲調拼音
    pinyin: Vec<String>,
    /// 權重（同長度時高者優先）
    weight: f32,
}

impl Entry {
    fn new(word: &str, weight: f32) -> Option<Self> {
        let chars: Vec<char> = opencc::to_simplified(word).chars().collect();
        if chars.is_empty() {
            return None;
        }
        let mut pinyin = Vec::with_capacity(chars.len());
        for c in &chars {
            // 非漢字（英數、符號）→ 交給字面替換處理
            pinyin.push(c.to_pinyin()?.plain().to_string());
        }
        Some(Self { output: word.to_string(), chars, pinyin, weight })
    }
}

/// 熱詞後處理器
pub struct HotwordCorrector {
    entries: Vec<Entry>,
    /// (小寫 ASCII, 熱詞原文)
    literals: Vec<(String, String)>,
    enabled: bool,
}

impl HotwordCorrector {
    /// 從 hotwords.txt 載入（檔案不存在 = 停用，不報錯）
    pub fn load(path: &Path, enabled: bool, min_chars: usize) -> Self {
        if !enabled {
            log::info!("熱詞後處理: 已停用");
            return Self { entries: Vec::new(), literals: Vec::new(), enabled: false };
        }
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => {
                log::info!("熱詞後處理: 未找到 {}，跳過", path.display());
                return Self { entries: Vec::new(), literals: Vec::new(), enabled: false };
            }
        };
        Self::from_lines(&content, min_chars, true)
    }

    fn from_lines(content: &str, min_chars: usize, enabled: bool) -> Self {
        let mut entries: Vec<Entry> = Vec::new();
        let mut literals: Vec<(String, String)> = Vec::new();
        let mut skipped = 0;

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split_whitespace();
            let Some(word) = parts.next() else { continue };
            let weight: f32 = parts.next().and_then(|w| w.parse().ok()).unwrap_or(3.0);
            if weight <= 0.0 {
                skipped += 1;
                continue;
            }

            if word.is_ascii() {
                if word.len() >= 2 {
                    literals.push((word.to_ascii_lowercase(), word.to_string()));
                }
                continue;
            }

            match Entry::new(word, weight) {
                Some(e) if e.chars.len() >= min_chars => entries.push(e),
                Some(_) => skipped += 1,
                None => skipped += 1,
            }
        }

        // 長詞優先（避免短詞先吃掉長詞），同長度權重高者優先
        entries.sort_by(|a, b| {
            b.chars.len().cmp(&a.chars.len()).then(
                b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal),
            )
        });
        // 長 ASCII 詞優先
        literals.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

        log::info!(
            "熱詞後處理: {} 條（ASCII {} 條，最短 {} 字，跳過 {} 條）",
            entries.len(), literals.len(), min_chars, skipped
        );

        Self { entries, literals, enabled }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled && (!self.entries.is_empty() || !self.literals.is_empty())
    }

    /// 對辨識結果做熱詞糾正
    pub fn correct(&self, text: &str) -> String {
        if !self.enabled || text.is_empty() {
            return text.to_string();
        }
        let text = self.correct_literals(text);
        self.correct_pinyin(&text)
    }

    /// ASCII 熱詞：不分大小寫的字面替換
    fn correct_literals(&self, text: &str) -> String {
        if self.literals.is_empty() {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut i = 0;
        'outer: while i < bytes.len() {
            for (lower, orig) in &self.literals {
                let n = lower.len();
                if i + n <= bytes.len() && bytes[i..i + n].eq_ignore_ascii_case(lower.as_bytes()) {
                    // 前後不可緊貼英文字母，避免 "api" 命中 "apix"
                    let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
                    let after_ok =
                        i + n == bytes.len() || !bytes[i + n].is_ascii_alphanumeric();
                    if before_ok && after_ok {
                        out.push_str(orig);
                        i += n;
                        continue 'outer;
                    }
                }
            }
            let ch = text[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    /// 漢字熱詞：無聲調拼音滑窗比對
    fn correct_pinyin(&self, text: &str) -> String {
        if self.entries.is_empty() {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let pinyin: Vec<Option<&'static str>> =
            chars.iter().map(|c| c.to_pinyin().map(|p| p.plain())).collect();

        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < chars.len() {
            let mut hit: Option<&Entry> = None;
            for e in &self.entries {
                let n = e.chars.len();
                if i + n > chars.len() {
                    continue;
                }
                // 窗口中每個字都必須是漢字
                if (0..n).any(|k| pinyin[i + k].is_none()) {
                    continue;
                }
                let mut same_py = 0usize;
                let mut same_char = 0usize;
                for k in 0..n {
                    if pinyin[i + k] == Some(e.pinyin[k].as_str()) {
                        same_py += 1;
                    }
                    if chars[i + k] == e.chars[k] {
                        same_char += 1;
                    }
                }
                if same_py != n || same_char == n {
                    continue; // 拼音不全等，或本來就正確
                }
                if n <= 2 && same_char == 0 {
                    continue; // 2 字詞至少 1 字相同，否則易誤改
                }
                hit = Some(e);
                break;
            }
            match hit {
                Some(e) => {
                    out.push_str(&e.output);
                    i += e.chars.len();
                }
                None => {
                    out.push(chars[i]);
                    i += 1;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(list: &str, min_chars: usize) -> HotwordCorrector {
        HotwordCorrector::from_lines(list, min_chars, true)
    }

    #[test]
    fn fixes_homophone_of_hotword() {
        let c = make("贾维斯 5.0\n编程 6.0\n", 2);
        // 甲维斯 → 贾维斯（三字，拼音全等）
        assert_eq!(c.correct("我想用甲维斯的接口"), "我想用贾维斯的接口");
        // 编成 → 编程（2 字，1 字相同）
        assert_eq!(c.correct("我在编成"), "我在编程");
    }

    #[test]
    fn keeps_correct_text_untouched() {
        let c = make("贾维斯 5.0\n", 2);
        assert_eq!(c.correct("贾维斯回来了"), "贾维斯回来了");
        assert_eq!(c.correct("今天天气不错"), "今天天气不错");
    }

    #[test]
    fn two_char_hotword_needs_one_matching_char() {
        let c = make("城市 5.0\n", 2);
        // 程式 → cheng shi，與「城市」拼音相同但一字都不同 → 不改
        assert_eq!(c.correct("这个程式很好"), "这个程式很好");
    }

    #[test]
    fn ascii_hotword_is_case_insensitive() {
        let c = make("ChatGPT 5.0\n", 2);
        assert_eq!(c.correct("我用 chatgpt 写代码"), "我用 ChatGPT 写代码");
        // 不應命中單詞內部
        assert_eq!(c.correct("chatgptx"), "chatgptx");
    }

    #[test]
    fn traditional_hotword_matches_simplified_output() {
        // 熱詞以繁體輸入，輸出保留繁體，仍能匹配模型的簡體結果
        let c = make("賈維斯 5.0\n", 2);
        assert_eq!(c.correct("用甲维斯开会"), "用賈維斯开会");
    }

    #[test]
    fn min_chars_filters_short_words() {
        let c = make("编程 6.0\n贾维斯 5.0\n", 3);
        assert_eq!(c.correct("我在编成"), "我在编成");
        assert_eq!(c.correct("用甲维斯"), "用贾维斯");
    }

    #[test]
    fn disabled_is_passthrough() {
        let c = HotwordCorrector::from_lines("贾维斯 5.0\n", 2, false);
        assert!(!c.is_enabled());
        assert_eq!(c.correct("用甲维斯"), "用甲维斯");
    }

    #[test]
    fn ignores_comments_and_blank_lines() {
        let c = make("# 注释\n\n编程 6.0\n", 2);
        assert_eq!(c.correct("编成"), "编程");
    }
}
