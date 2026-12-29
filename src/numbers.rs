// src/numbers.rs — 中文數字 → 阿拉伯數字
//
// 例：
//   三百五十元   → 350元
//   二零二六年   → 2026年
//   三點五       → 3.5
//   百分之三十   → 30%
//   兩隻         → 2隻
//
// smart 模式（預設）只轉換「明確是數字」的片段：
//   - 含單位（十百千萬億）的數字，如 十五、一千零五
//   - 兩個字以上的數字段，如 二零二六、一二三
//   - 單一數字後面接量詞，如 三個、兩隻
// 避免「一起」「一定」「十分好」「百姓」被誤轉。
// always 模式則所有中文數字一律轉換。

use crate::config::NumbersConfig;

/// 單一數字後面出現這些量詞時才轉換（避免「一起」「一定」被誤轉）
const MEASURE_WORDS: &[char] = &[
    '個', '隻', '張', '條', '件', '本', '杯', '碗', '瓶', '罐', '盒', '包', '塊', '片', '粒',
    '支', '枝', '部', '架', '台', '臺', '輛', '艘', '對', '雙', '套', '批', '組', '隊', '名',
    '位', '人', '戶', '家', '所', '間', '層', '樓', '號', '歲', '元', '蚊', '毫', '仙', '米',
    '公', '度', '成', '倍', '頁', '章', '節', '次', '場', '班', '堂', '份', '項', '款', '期',
    '屆', '任', '步', '輪', '回', '遍', '趟', '圈', '呎', '吋', '磅', '天', '日', '月', '年',
    '週', '秒',
];

/// 整體保持原樣的中文數字詞（避免把成語、概數誤轉）
const SMART_SKIP: &[&str] = &[
    "一一", "萬一", "兩三", "三五", "一五一十", "三三兩兩", "七七八八",
];

fn digit_value(c: char) -> Option<u64> {
    Some(match c {
        '零' | '〇' => 0,
        '一' => 1,
        '二' | '兩' => 2,
        '三' => 3,
        '四' => 4,
        '五' => 5,
        '六' => 6,
        '七' => 7,
        '八' => 8,
        '九' => 9,
        _ => return None,
    })
}

fn unit_value(c: char) -> Option<u64> {
    Some(match c {
        '十' => 10,
        '百' => 100,
        '千' => 1_000,
        '萬' => 10_000,
        '億' => 100_000_000,
        _ => return None,
    })
}

fn is_numeral(c: char) -> bool {
    digit_value(c).is_some() || unit_value(c).is_some()
}

/// 把一段中文數字轉成阿拉伯數字字串
fn render_run(run: &str) -> Option<String> {
    if run.chars().any(|c| unit_value(c).is_some()) {
        parse_int(run).map(|v| v.to_string())
    } else {
        let mut s = String::with_capacity(run.len());
        for c in run.chars() {
            s.push(char::from_digit(digit_value(c)? as u32, 10)?);
        }
        Some(s)
    }
}

/// 位置記數法：「一千零五」→ 1005、「三萬五千」→ 35000
/// 亦支援口語省略尾級單位：「一百五」→ 150、「三千五」→ 3500、「一萬一」→ 11000
fn parse_int(run: &str) -> Option<u64> {
    let mut total: u64 = 0;
    let mut section: u64 = 0;
    let mut number: u64 = 0;
    let mut last_unit: u64 = 0;
    let mut zero_seen = false;

    for c in run.chars() {
        if let Some(d) = digit_value(c) {
            number = d;
            if d == 0 {
                zero_seen = true;
            }
            continue;
        }

        let unit = unit_value(c)?;
        if unit >= 10_000 {
            let sec = section.saturating_add(number);
            total = total.saturating_add(sec.max(1).saturating_mul(unit));
            section = 0;
        } else {
            let n = if number == 0 { 1 } else { number };
            section = section.saturating_add(n.saturating_mul(unit));
        }
        number = 0;
        last_unit = unit;
        zero_seen = false;
    }

    if number != 0 && last_unit >= 100 && !zero_seen {
        section = section.saturating_add(number.saturating_mul(last_unit / 10));
    } else {
        section = section.saturating_add(number);
    }
    Some(total.saturating_add(section))
}

/// 從 start 起讀一個數字（可含小數），回傳（轉換後文字, 結束位置）
fn number_at(chars: &[char], start: usize, decimal: bool) -> Option<(String, usize)> {
    let mut end = start;
    while end < chars.len() && is_numeral(chars[end]) {
        end += 1;
    }
    if end == start {
        return None;
    }

    let run: String = chars[start..end].iter().collect();
    let int_text = render_run(&run)?;

    if decimal && end < chars.len() && chars[end] == '點' {
        let fs = end + 1;
        let mut fe = fs;
        while fe < chars.len() && digit_value(chars[fe]).is_some() {
            fe += 1;
        }
        // 小數位之後必須是數字以外字元，否則視為時間（三點五十分）
        let clean_end = fe == chars.len() || !is_numeral(chars[fe]);
        if fe > fs && clean_end {
            let mut frac = String::new();
            for &c in &chars[fs..fe] {
                frac.push(char::from_digit(digit_value(c)? as u32, 10)?);
            }
            return Some((format!("{}.{}", int_text, frac), fe));
        }
    }

    Some((int_text, end))
}

/// 判斷這段數字是否該轉換
fn should_convert(
    run: &str,
    prev: Option<char>,
    next: Option<char>,
    next2: Option<char>,
    smart: bool,
) -> bool {
    if !smart {
        return true;
    }
    if SMART_SKIP.contains(&run) {
        return false;
    }
    // 「千萬不要」「千萬別」是副詞，不是一千萬
    if run == "千萬" && matches!(next, Some('不' | '要' | '別' | '唔' | '記')) {
        return false;
    }
    if run.chars().count() >= 2 {
        return true;
    }

    let c = run.chars().next().unwrap();
    if prev == Some('第') {
        return true;
    }

    match next {
        // 「一點」多半是「一點點」；「一點鐘」「一點半」才是時間
        Some('點') => {
            if c == '一' {
                matches!(next2, Some('鐘' | '鍾' | '半'))
            } else {
                true
            }
        }
        // 「十分重要」是副詞；「五分鐘」才是時間
        Some('分') => matches!(next2, Some('鐘' | '鍾')),
        Some(n) => MEASURE_WORDS.contains(&n),
        None => false,
    }
}

/// 中文數字 → 阿拉伯數字
pub fn convert(text: &str, cfg: &NumbersConfig) -> String {
    if !cfg.enabled || text.is_empty() {
        return text.to_string();
    }

    let smart = !matches!(cfg.mode.to_ascii_lowercase().as_str(), "always" | "all");
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;

    while i < chars.len() {
        // 「百分之三十」→「30%」
        if cfg.percent
            && i + 3 <= chars.len()
            && chars[i] == '百'
            && chars[i + 1] == '分'
            && chars[i + 2] == '之'
        {
            if let Some((num, end)) = number_at(&chars, i + 3, cfg.decimal) {
                let dangling = end < chars.len() && chars[end] == '點';
                if !dangling {
                    out.push_str(&num);
                    out.push('%');
                    i = end;
                    continue;
                }
            }
        }

        if !is_numeral(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }

        let start = i;
        let mut end = i;
        while end < chars.len() && is_numeral(chars[end]) {
            end += 1;
        }

        // 小數：「三點五」→「3.5」
        if cfg.decimal && end < chars.len() && chars[end] == '點' {
            if let Some((num, next)) = number_at(&chars, start, true) {
                if next > end {
                    out.push_str(&num);
                    i = next;
                    continue;
                }
            }
        }

        let run: String = chars[start..end].iter().collect();
        let prev = start.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(end).copied();
        let next2 = chars.get(end + 1).copied();

        if should_convert(&run, prev, next, next2, smart) {
            if let Some(s) = render_run(&run) {
                out.push_str(&s);
                i = end;
                continue;
            }
        }

        out.extend(&chars[start..end]);
        i = end;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(s: &str) -> String {
        convert(s, &NumbersConfig::default())
    }

    #[test]
    fn integers_with_units() {
        assert_eq!(conv("三百五十元"), "350元");
        assert_eq!(conv("一千零五"), "1005");
        assert_eq!(conv("三萬五千"), "35000");
        assert_eq!(conv("十五"), "15");
        assert_eq!(conv("一億"), "100000000");
    }

    #[test]
    fn colloquial_omitted_unit() {
        assert_eq!(conv("一百五"), "150");
        assert_eq!(conv("三千五"), "3500");
        assert_eq!(conv("一萬一"), "11000");
        // 有「零」時不可套用省略規則
        assert_eq!(conv("一百零五"), "105");
    }

    #[test]
    fn digit_sequences() {
        assert_eq!(conv("二零二六年"), "2026年");
        assert_eq!(conv("一二三"), "123");
        assert_eq!(conv("一零五"), "105");
    }

    #[test]
    fn decimals() {
        assert_eq!(conv("三點五"), "3.5");
        assert_eq!(conv("零點五"), "0.5");
        assert_eq!(conv("十二點五"), "12.5");
        assert_eq!(conv("三點一四"), "3.14");
    }

    #[test]
    fn percent() {
        assert_eq!(conv("百分之三十"), "30%");
        assert_eq!(conv("百分之三"), "3%");
        assert_eq!(conv("百分之三點五"), "3.5%");
    }

    #[test]
    fn single_digit_with_measure_word() {
        assert_eq!(conv("兩隻"), "2隻");
        assert_eq!(conv("三個人"), "3個人");
        assert_eq!(conv("五蚊"), "5蚊");
        assert_eq!(conv("第一"), "第1");
        assert_eq!(conv("五月"), "5月");
    }

    #[test]
    fn time_expressions() {
        assert_eq!(conv("三點鐘"), "3點鐘");
        assert_eq!(conv("三點半"), "3點半");
        assert_eq!(conv("五分鐘"), "5分鐘");
        assert_eq!(conv("十分鐘"), "10分鐘");
        // 時間口語「三點五十分」不可誤判成小數
        assert_eq!(conv("三點五十分"), "3點50分");
    }

    #[test]
    fn keep_non_numeric_words() {
        assert_eq!(conv("一起"), "一起");
        assert_eq!(conv("一定"), "一定");
        assert_eq!(conv("十分重要"), "十分重要");
        assert_eq!(conv("一點都不"), "一點都不");
        assert_eq!(conv("百姓"), "百姓");
        assert_eq!(conv("萬一"), "萬一");
        assert_eq!(conv("千萬不要"), "千萬不要");
        assert_eq!(conv("兩三個人"), "兩三個人");
    }

    #[test]
    fn disabled_keeps_original() {
        let cfg = NumbersConfig { enabled: false, ..NumbersConfig::default() };
        assert_eq!(convert("三百五十元", &cfg), "三百五十元");
    }

    #[test]
    fn always_mode_converts_everything() {
        let cfg = NumbersConfig { mode: "always".into(), ..NumbersConfig::default() };
        assert_eq!(convert("一起", &cfg), "1起");
        assert_eq!(convert("三百五十元", &cfg), "350元");
    }

    #[test]
    fn arabic_digits_untouched() {
        assert_eq!(conv("2026年 3.5%"), "2026年 3.5%");
        assert_eq!(conv("H T M L"), "H T M L");
        assert_eq!(conv(""), "");
    }
}
