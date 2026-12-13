// src/punctuation.rs — 規則標點

/// 給無標點文本追加句末標點
pub fn add_punctuation(text: &str) -> String {
    if text.is_empty() { return text.to_string(); }

    let trimmed = text.trim();
    if trimmed.is_empty() { return text.to_string(); }

    let last = trimmed.chars().last().unwrap();

    // 已有標點不重複加
    if "。？！，、；：…".contains(last) {
        return trimmed.to_string();
    }

    let mut result = trimmed.to_string();

    // 問句語氣詞
    if "嗎呢吧嘛麼".contains(last) {
        result.push('？');
    }
    // 感嘆語氣詞
    else if "啊哇呀哦耶".contains(last) {
        result.push('！');
    }
    // 預設句號
    else {
        result.push('。');
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_period() {
        assert_eq!(add_punctuation("你好世界"), "你好世界。");
    }

    #[test]
    fn test_question() {
        assert_eq!(add_punctuation("你好嗎"), "你好嗎？");
        assert_eq!(add_punctuation("是不是呢"), "是不是呢？");
    }

    #[test]
    fn test_exclamation() {
        assert_eq!(add_punctuation("太好了啊"), "太好了啊！");
    }

    #[test]
    fn test_existing_punctuation() {
        assert_eq!(add_punctuation("你好。"), "你好。");
        assert_eq!(add_punctuation("是嗎？"), "是嗎？");
    }

    #[test]
    fn test_empty() {
        assert_eq!(add_punctuation(""), "");
        assert_eq!(add_punctuation("  "), "  ");
    }
}