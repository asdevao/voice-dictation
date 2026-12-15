//! Local text post-processing rules applied to the recognized text.
//!
//! The rules work on the final text only; they never touch the transcript that
//! is stored as the source text of a history record.
//!
//! Every function is pure and deterministic so the behavior can be unit tested
//! without a running application.

use crate::types::PunctuationMode;

/// Trailing punctuation policy of the local rule engine.
///
/// The settings currently map `smart` to [`PunctuationRule::Keep`] and
/// `noTrailingPeriod` to [`PunctuationRule::TrimTrailing`]. [`PunctuationRule::StripAll`]
/// is ready for a future settings value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PunctuationRule {
    /// Keep the punctuation exactly as delivered.
    Keep,
    /// Remove the sentence-ending punctuation at the very end of the text.
    TrimTrailing,
    /// Remove every standard CJK and ASCII sentence punctuation mark.
    StripAll,
}

impl From<PunctuationMode> for PunctuationRule {
    fn from(mode: PunctuationMode) -> Self {
        match mode {
            PunctuationMode::Smart => Self::Keep,
            PunctuationMode::NoTrailingPeriod => Self::TrimTrailing,
        }
    }
}

/// Sentence-ending punctuation removed by [`PunctuationRule::TrimTrailing`].
const SENTENCE_END: &[char] = &['。', '.', '！', '!', '？', '?', '…'];

/// Punctuation that is never preceded by a space.
const NO_SPACE_BEFORE: &[char] = &[
    '，', '。', '！', '？', '；', '：', '、', '）', '】', '》', '”', '’', '…', '.', ',', '!', '?',
    ';', ':', ')', '“', '‘', '（', '【', '《', '「', '『',
];

/// CJK punctuation that is never followed by a space. ASCII `,` `.` `!` `?`
/// keep the following space because it separates English words.
const NO_SPACE_AFTER: &[char] = &[
    '，', '。', '！', '？', '；', '：', '、', '（', '【', '《', '“', '‘', '…', '「', '『',
];

/// Punctuation removed by [`PunctuationRule::StripAll`].
const STRIPPED: &[char] = &[
    '。', '，', '、', '；', '：', '！', '？', '…', '.', ',', ';', ':', '!', '?',
];

fn contains(marks: &[char], mark: char) -> bool {
    marks.contains(&mark)
}

/// Tidies whitespace: the text is trimmed, runs of whitespace become one space
/// and stray spaces around punctuation are removed.
pub fn normalize_punctuation_spacing(text: &str) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for &mark in &chars {
        if mark.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            let keep_space = out
                .chars()
                .last()
                .is_some_and(|previous| !contains(NO_SPACE_AFTER, previous))
                && !contains(NO_SPACE_BEFORE, mark);
            if keep_space {
                out.push(' ');
            }
            pending_space = false;
        }
        out.push(mark);
    }
    out.trim_end().to_string()
}

/// Removes the sentence-ending punctuation at the end of the text.
pub fn trim_trailing_punctuation(text: &str) -> String {
    let trimmed = text.trim_end();
    let mut end = trimmed.len();
    for mark in trimmed.chars().rev() {
        if !contains(SENTENCE_END, mark) {
            break;
        }
        end -= mark.len_utf8();
    }
    trimmed[..end].trim_end().to_string()
}

/// Removes every standard CJK and ASCII sentence punctuation mark. Words that
/// were only separated by punctuation keep one space between them, and the
/// decimal point of a number is kept.
pub fn strip_all_punctuation(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for (index, &mark) in chars.iter().enumerate() {
        if mark.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if contains(STRIPPED, mark) {
            if let (Some(before), Some(after)) =
                (chars.get(index.wrapping_sub(1)), chars.get(index + 1))
            {
                if mark == '.' && before.is_ascii_digit() && after.is_ascii_digit() {
                    // The decimal point belongs to the number and stays.
                    if pending_space {
                        out.push(' ');
                        pending_space = false;
                    }
                    out.push(mark);
                    continue;
                }
                if separates_words(*before, *after) {
                    pending_space = !out.is_empty();
                }
            }
            // A mark at the very start or the very end is simply dropped.
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(mark);
    }
    out.trim().to_string()
}

/// `true` when a removed punctuation mark stood between two word characters
/// and at least one of them is Latin, so the two words need a space to stay
/// apart. CJK words are written without spaces between them.
fn separates_words(before: char, after: char) -> bool {
    before.is_alphanumeric()
        && after.is_alphanumeric()
        && (before.is_ascii_alphanumeric() || after.is_ascii_alphanumeric())
}

/// Applies `rule` to `text`. Whitespace around punctuation is tidied first.
pub fn apply_punctuation(text: &str, rule: PunctuationRule) -> String {
    let tidied = normalize_punctuation_spacing(text);
    match rule {
        PunctuationRule::Keep => tidied,
        PunctuationRule::TrimTrailing => trim_trailing_punctuation(&tidied),
        PunctuationRule::StripAll => strip_all_punctuation(&tidied),
    }
}

/// Applies the punctuation `mode` of the settings to `text`.
///
/// An input that carries only punctuation returns an empty string; callers
/// fall back to the original text in that case.
pub fn apply_punctuation_mode(text: &str, mode: PunctuationMode) -> String {
    apply_punctuation(text, PunctuationRule::from(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHINESE: &str = " 今天下午3点开产品评审会 ， 哦不对 ， 是明天上午10点。 ";
    const ENGLISH: &str = "  Let's meet at 3.5 , ok ? I will bring the laptop. ";
    const MIXED: &str = " OK ， 明天上午10点开会。";

    #[test]
    fn keep_mode_only_tidies_whitespace_around_punctuation() {
        assert_eq!(
            apply_punctuation(CHINESE, PunctuationRule::Keep),
            "今天下午3点开产品评审会，哦不对，是明天上午10点。"
        );
        assert_eq!(
            apply_punctuation(ENGLISH, PunctuationRule::Keep),
            "Let's meet at 3.5, ok? I will bring the laptop."
        );
        assert_eq!(
            apply_punctuation(MIXED, PunctuationRule::Keep),
            "OK，明天上午10点开会。"
        );
    }

    #[test]
    fn trim_trailing_mode_removes_only_the_ending_marks() {
        assert_eq!(
            apply_punctuation(CHINESE, PunctuationRule::TrimTrailing),
            "今天下午3点开产品评审会，哦不对，是明天上午10点"
        );
        assert_eq!(
            apply_punctuation(ENGLISH, PunctuationRule::TrimTrailing),
            "Let's meet at 3.5, ok? I will bring the laptop"
        );
        assert_eq!(
            apply_punctuation(MIXED, PunctuationRule::TrimTrailing),
            "OK，明天上午10点开会"
        );
        assert_eq!(
            apply_punctuation("真的吗？！", PunctuationRule::TrimTrailing),
            "真的吗"
        );
        assert_eq!(
            apply_punctuation("你好。再见。", PunctuationRule::TrimTrailing),
            "你好。再见"
        );
        assert_eq!(
            apply_punctuation("他说：“走吧。”", PunctuationRule::TrimTrailing),
            "他说：“走吧。”"
        );
        assert_eq!(
            apply_punctuation("没有标点", PunctuationRule::TrimTrailing),
            "没有标点"
        );
    }

    #[test]
    fn strip_all_mode_removes_every_sentence_mark() {
        assert_eq!(
            apply_punctuation(CHINESE, PunctuationRule::StripAll),
            "今天下午3点开产品评审会哦不对是明天上午10点"
        );
        assert_eq!(
            apply_punctuation(ENGLISH, PunctuationRule::StripAll),
            "Let's meet at 3.5 ok I will bring the laptop"
        );
        assert_eq!(
            apply_punctuation(MIXED, PunctuationRule::StripAll),
            "OK 明天上午10点开会"
        );
        assert_eq!(
            apply_punctuation("Hello,world! How are you?", PunctuationRule::StripAll),
            "Hello world How are you"
        );
        assert_eq!(
            apply_punctuation("我们3.5点开会，OK？", PunctuationRule::StripAll),
            "我们3.5点开会 OK"
        );
        assert_eq!(apply_punctuation("。！？", PunctuationRule::StripAll), "");
        assert_eq!(
            apply_punctuation("Version 1.2.3 is live, v2.", PunctuationRule::StripAll),
            "Version 1.2.3 is live v2"
        );
        assert_eq!(
            apply_punctuation("你好，world。", PunctuationRule::StripAll),
            "你好 world"
        );
    }

    #[test]
    fn settings_modes_map_to_rules() {
        assert_eq!(
            PunctuationRule::from(PunctuationMode::Smart),
            PunctuationRule::Keep
        );
        assert_eq!(
            PunctuationRule::from(PunctuationMode::NoTrailingPeriod),
            PunctuationRule::TrimTrailing
        );
        assert_eq!(
            apply_punctuation_mode("明天上午10点开会。", PunctuationMode::NoTrailingPeriod),
            "明天上午10点开会"
        );
        assert_eq!(
            apply_punctuation_mode("明天上午10点开会。", PunctuationMode::Smart),
            "明天上午10点开会。"
        );
    }

    #[test]
    fn empty_and_whitespace_input_stay_empty() {
        for rule in [
            PunctuationRule::Keep,
            PunctuationRule::TrimTrailing,
            PunctuationRule::StripAll,
        ] {
            assert_eq!(apply_punctuation("", rule), "");
            assert_eq!(apply_punctuation("  \n\t ", rule), "");
        }
    }

    #[test]
    fn whitespace_is_tidied_without_touching_english_spacing() {
        assert_eq!(
            normalize_punctuation_spacing("你好 ， 世界 ！  再见"),
            "你好，世界！再见"
        );
        assert_eq!(
            normalize_punctuation_spacing("他说 ： “ 明天开会 ” 。"),
            "他说：“明天开会”。"
        );
        assert_eq!(
            normalize_punctuation_spacing("Hello ,   world . How\nare you ?"),
            "Hello, world. How are you?"
        );
        assert_eq!(
            normalize_punctuation_spacing("我们 用 普通话"),
            "我们 用 普通话"
        );
    }
}
