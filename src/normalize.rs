// src/normalize.rs — 英文縮寫空格修復
//
// ASR（字元級詞表）會把英文縮寫切成單字母或短片段，並在 token 之間插入空格：
//   "H T M L" / "HT M L" → "HTML"
//   "HK PL"              → "HKPL"
//   "用H T M L寫"        → "用HTML寫"
//
// 規則：連續 ≥2 個「開頭為 1~3 個大寫字母」的 token 視為同一縮寫，去掉中間空格；
// 但若該串包含常見英文單詞（OK / NO / US / AI …）則保持原樣，避免把
// "OK GO"、"US UK" 這類正常詞組誤併。數字、標點、其他小寫字母都會中斷合併。

/// 不參與合併的常見全大寫英文單詞
const STOP_WORDS: &[&str] = &[
    "OK", "NO", "GO", "HI", "BY", "DO", "SO", "TO", "OF", "ON", "IN", "AT", "AS", "AN", "OR",
    "IS", "BE", "WE", "HE", "ME", "MY", "UP", "IF", "US", "UK", "AI", "IT", "TV", "PC", "ID",
    "PM", "AM", "HR", "QA", "EX",
];

/// 修復被空格切開的英文縮寫
pub fn join_letter_spacing(text: &str) -> String {
    let tokens: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut i = 0;

    while i < tokens.len() {
        if !split_token(tokens[i]).is_fragment() {
            out.push(tokens[i].to_string());
            i += 1;
            continue;
        }

        // 往後併：中間的 token 不可帶前綴（例如 "用T" 必須另起一段）
        let mut j = i + 1;
        while j < tokens.len() {
            let p = split_token(tokens[j]);
            if !p.is_fragment() || !p.prefix.is_empty() {
                break;
            }
            j += 1;
        }

        let run: Vec<Part> = tokens[i..j].iter().map(|t| split_token(t)).collect();
        if should_merge(&run) {
            let mut merged = String::new();
            merged.push_str(run[0].prefix);
            for p in &run {
                merged.push_str(p.core);
            }
            merged.push_str(run[run.len() - 1].suffix);
            out.push(merged);
        } else {
            out.extend(run.iter().map(|p| p.original.to_string()));
        }
        i = j;
    }

    out.join(" ")
}

/// token 拆成「前綴 + 連續大寫核心 + 後綴」
struct Part<'a> {
    original: &'a str,
    prefix: &'a str,
    core: &'a str,
    suffix: &'a str,
}

impl Part<'_> {
    /// 可作為縮寫片段：核心 1~3 個大寫字母，前後只允許非 ASCII 字母數字（如中文、標點）
    fn is_fragment(&self) -> bool {
        let n = self.core.chars().count();
        if !(1..=3).contains(&n) {
            return false;
        }
        let ok_affix = |s: &str| !s.chars().any(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        ok_affix(self.prefix) && ok_affix(self.suffix)
    }
}

fn split_token(token: &str) -> Part<'_> {
    let Some((start, _)) = token.char_indices().find(|(_, c)| c.is_ascii_uppercase()) else {
        return Part { original: token, prefix: token, core: "", suffix: "" };
    };

    let rest = &token[start..];
    let core_len = rest.chars().take_while(|c| c.is_ascii_uppercase()).count();
    let end = start + rest.char_indices().nth(core_len).map(|(i, _)| i).unwrap_or(rest.len());

    Part {
        original: token,
        prefix: &token[..start],
        core: &token[start..end],
        suffix: &token[end..],
    }
}

fn should_merge(run: &[Part]) -> bool {
    if run.len() < 2 {
        return false;
    }
    if run.iter().any(|p| STOP_WORDS.contains(&p.core)) {
        return false;
    }
    // 只有首段可帶前綴、末段可帶後綴
    if run[1..].iter().any(|p| !p.prefix.is_empty()) || run[..run.len() - 1].iter().any(|p| !p.suffix.is_empty()) {
        return false;
    }

    // 有單字母（拼字）或至少兩個 ≤2 字母的片段，才視為同一縮寫。
    // 例如 "H T M L"、"HT M L"、"HK PL" 會合併；
    // "CSS JS"（3+2）保持原樣，避免把兩個獨立縮寫黏在一起。
    let singles = run.iter().filter(|p| p.core.chars().count() == 1).count();
    let shorts = run.iter().filter(|p| p.core.chars().count() <= 2).count();
    singles > 0 || shorts >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spelled_acronym() {
        assert_eq!(join_letter_spacing("H T M L"), "HTML");
        assert_eq!(join_letter_spacing("HT M L"), "HTML");
        assert_eq!(join_letter_spacing("A P I"), "API");
    }

    #[test]
    fn test_two_letter_groups() {
        assert_eq!(join_letter_spacing("HK PL"), "HKPL");
        assert_eq!(join_letter_spacing("B T C E T H"), "BTCETH");
    }

    #[test]
    fn test_keep_separate_acronyms() {
        assert_eq!(join_letter_spacing("CSS JS"), "CSS JS");
        assert_eq!(join_letter_spacing("HTML CSS"), "HTML CSS");
    }

    #[test]
    fn test_keep_normal_english() {
        assert_eq!(join_letter_spacing("I am fine"), "I am fine");
        assert_eq!(join_letter_spacing("OK GO"), "OK GO");
        assert_eq!(join_letter_spacing("US UK"), "US UK");
    }

    #[test]
    fn test_mixed_chinese() {
        assert_eq!(join_letter_spacing("H T M L 文件"), "HTML 文件");
        assert_eq!(join_letter_spacing("打開 H K 測試"), "打開 HK 測試");
        assert_eq!(join_letter_spacing("用H T M L寫"), "用HTML寫");
        assert_eq!(join_letter_spacing("寫H T M L"), "寫HTML");
        assert_eq!(join_letter_spacing("H T M L檔"), "HTML檔");
    }

    #[test]
    fn test_trailing_punctuation() {
        assert_eq!(join_letter_spacing("H T M L。"), "HTML。");
        assert_eq!(join_letter_spacing("H T M L，然後"), "HTML，然後");
        assert_eq!(join_letter_spacing("HK PL?"), "HKPL?");
    }

    #[test]
    fn test_no_change() {
        assert_eq!(join_letter_spacing("你好世界"), "你好世界");
        assert_eq!(join_letter_spacing("HTML"), "HTML");
        assert_eq!(join_letter_spacing(""), "");
    }
}
