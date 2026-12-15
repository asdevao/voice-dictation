//! Pure text comparison for automatic hot words (R43): finds what the user
//! typed manually after a paste and splits it into dictionary candidates.

/// Time after a paste during which manual edits are observed.
pub const OBSERVE_AFTER_PASTE_MS: u64 = 15_000;
/// Time without input after which the control text is read once.
pub const IDLE_BEFORE_READ_MS: u64 = 1_500;
/// Upper bound for one UI Automation read of the control text.
pub const READ_TIMEOUT_MS: u64 = 1_000;
/// Chinese candidate length limits, in Han characters.
pub const MIN_CHINESE_CHARS: usize = 2;
pub const MAX_CHINESE_CHARS: usize = 20;
/// Minimum number of letters in an English candidate.
pub const MIN_ENGLISH_LETTERS: usize = 2;
/// Maximum candidates taken from one paste.
pub const MAX_CANDIDATES_PER_PASTE: usize = 5;
/// Countdown of the hot-word notice.
pub const TOAST_DURATION_MS: u64 = 3_000;

fn is_han(c: char) -> bool {
    matches!(
        c as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2EBEF
            | 0x30000..=0x3134A
    )
}

/// Returns the part of `text_now` that is missing from `text_before`:
/// the stretch between the common prefix and the common suffix. `None` when
/// nothing was added (identical texts, deletion only, whitespace only).
pub fn added_fragment(text_before: &str, text_now: &str) -> Option<String> {
    let before: Vec<char> = text_before.chars().collect();
    let now: Vec<char> = text_now.chars().collect();
    let common = before.len().min(now.len());
    let mut start = 0;
    while start < common && before[start] == now[start] {
        start += 1;
    }
    let mut end_before = before.len();
    let mut end_now = now.len();
    while end_before > start && end_now > start && before[end_before - 1] == now[end_now - 1] {
        end_before -= 1;
        end_now -= 1;
    }
    if end_now <= start {
        return None;
    }
    let added: String = now[start..end_now].iter().collect();
    if added.trim().is_empty() {
        return None;
    }
    Some(added)
}

/// Splits a fragment into candidate runs: Han characters, or alphanumeric
/// characters. Everything else separates runs. Runs that are too short or
/// too long are dropped.
pub fn split_candidates(fragment: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut run = String::new();
    let mut run_is_han = false;

    fn flush(run: &mut String, run_is_han: bool, out: &mut Vec<String>) {
        if !run.is_empty() {
            let length = run.chars().count();
            let keep = if run_is_han {
                (MIN_CHINESE_CHARS..=MAX_CHINESE_CHARS).contains(&length)
            } else {
                run.chars().filter(|c| c.is_alphabetic()).count() >= MIN_ENGLISH_LETTERS
            };
            if keep {
                out.push(std::mem::take(run));
            }
        }
        run.clear();
    }

    for c in fragment.chars() {
        let c_is_han = is_han(c);
        if !(c_is_han || c.is_alphanumeric()) || (!run.is_empty() && c_is_han != run_is_han) {
            flush(&mut run, run_is_han, &mut candidates);
        }
        if c_is_han || c.is_alphanumeric() {
            run.push(c);
            run_is_han = c_is_han;
        }
    }
    flush(&mut run, run_is_han, &mut candidates);
    candidates
}

/// Candidates learned from one edit: the words the user added, without those
/// already in the pasted text or in the dictionary (English compared without
/// regard to case), at most [`MAX_CANDIDATES_PER_PASTE`].
pub fn extract_candidates(
    pasted_text: &str,
    text_before: &str,
    text_now: &str,
    dictionary_words: &[String],
) -> Vec<String> {
    let Some(fragment) = added_fragment(text_before, text_now) else {
        return Vec::new();
    };
    let pasted_lower = pasted_text.to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for candidate in split_candidates(&fragment) {
        let lower = candidate.to_lowercase();
        if pasted_lower.contains(&lower) {
            continue;
        }
        if dictionary_words
            .iter()
            .any(|word| word.to_lowercase() == lower)
        {
            continue;
        }
        if out.iter().any(|word| word.to_lowercase() == lower) {
            continue;
        }
        out.push(candidate);
        if out.len() >= MAX_CANDIDATES_PER_PASTE {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_added_after_paste() {
        let out = extract_candidates("今天开会", "今天开会", "今天开会 讨论预算", &[]);
        assert_eq!(out, vec!["讨论预算"]);
    }

    #[test]
    fn english_added_before_paste() {
        let out = extract_candidates("hello", "hello", "Note: hello", &[]);
        assert_eq!(out, vec!["Note"]);
    }

    #[test]
    fn insertion_in_the_middle_of_the_pasted_text() {
        let out = extract_candidates("我去北京出差", "我去北京出差", "我去上海和北京出差", &[]);
        // Everything between the common prefix and the common suffix.
        assert_eq!(out, vec!["上海和"]);
    }

    #[test]
    fn deletion_is_not_an_addition() {
        assert_eq!(added_fragment("今天开会", "今天"), None);
        assert_eq!(added_fragment("今天开会", "今天开会"), None);
        assert_eq!(added_fragment("abc", "abc"), None);
        assert_eq!(
            extract_candidates("今天开会", "今天开会", "今天", &[]),
            Vec::<String>::new()
        );
        assert_eq!(
            extract_candidates("abc", "abc", "ab", &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn words_of_the_pasted_text_and_of_the_dictionary_are_skipped() {
        // "闽南" occurs inside the pasted "闽南语", so it is not new.
        assert_eq!(
            extract_candidates("闽南语 很好", "闽南语 很好", "闽南语 很好 闽南", &[]),
            Vec::<String>::new()
        );
        assert_eq!(
            extract_candidates("hello", "hello", "hello world", &[]),
            vec!["world"]
        );
        // Dictionary comparison ignores case.
        assert_eq!(
            extract_candidates("hello", "hello", "hello world", &["WORLD".to_string()]),
            Vec::<String>::new()
        );
        assert_eq!(
            extract_candidates("闽南语很好", "闽南语很好", "闽南语很好 福建话", &[]),
            vec!["福建话"]
        );
        assert_eq!(
            extract_candidates("hello", "hello", "hello hello", &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn repeated_candidates_are_reported_once() {
        let out = extract_candidates("a", "a", "a 词组 词组", &[]);
        assert_eq!(out, vec!["词组"]);
        let mixed_case = extract_candidates("a", "a", "a Foo foo", &[]);
        assert_eq!(mixed_case, vec!["Foo"]);
    }

    #[test]
    fn length_limits() {
        assert_eq!(split_candidates("我"), Vec::<String>::new());
        assert_eq!(split_candidates("词语"), vec!["词语"]);
        let twenty_han = "字".repeat(MAX_CHINESE_CHARS);
        assert_eq!(split_candidates(&twenty_han), vec![twenty_han.clone()]);
        assert_eq!(
            split_candidates(&format!("{twenty_han}字")),
            Vec::<String>::new()
        );
        assert_eq!(split_candidates("a x"), Vec::<String>::new());
        assert_eq!(split_candidates("AI"), vec!["AI"]);
        assert_eq!(split_candidates("Windows11"), vec!["Windows11"]);
        assert_eq!(split_candidates("2026"), Vec::<String>::new());
    }

    #[test]
    fn punctuation_and_whitespace_separate_candidates() {
        assert_eq!(split_candidates("你好，世界！"), vec!["你好", "世界"]);
        assert_eq!(
            split_candidates("foo-bar baz.qux"),
            vec!["foo", "bar", "baz", "qux"]
        );
        assert_eq!(split_candidates("第3季度"), vec!["季度"]);
        assert_eq!(split_candidates("，。！"), Vec::<String>::new());
    }

    #[test]
    fn at_most_five_candidates_per_paste() {
        let out = extract_candidates("", "", "甲一 乙二 丙三 丁四 戊五 己六 庚七", &[]);
        assert_eq!(out, vec!["甲一", "乙二", "丙三", "丁四", "戊五"]);
    }

    #[test]
    fn whitespace_only_changes_are_not_additions() {
        assert_eq!(added_fragment("abc", "abc  "), None);
        assert_eq!(added_fragment("", "  "), None);
        assert_eq!(added_fragment("", ""), None);
    }

    #[test]
    fn replacement_keeps_only_the_new_part() {
        assert_eq!(
            added_fragment("我爱北京", "我爱上海"),
            Some("上海".to_string())
        );
        assert_eq!(added_fragment("ab", "aXbY"), Some("XbY".to_string()));
    }
}
