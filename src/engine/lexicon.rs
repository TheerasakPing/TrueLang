//! Built-in Thai and English lexicons embedded at compile time for zero-cost startup.

use std::collections::HashSet;
use std::sync::OnceLock;

use crate::models::LayoutId;

static EN_WORDS_RAW: &str = include_str!("../../assets/en_words.txt");
static TH_WORDS_RAW: &str = include_str!("../../assets/th_words.txt");

struct LexiconData {
    en_words: Vec<&'static str>,
    en_set: HashSet<&'static str>,
    th_words: Vec<&'static str>,
    th_set: HashSet<&'static str>,
    max_th_chars: usize,
}

static LEXICON: OnceLock<LexiconData> = OnceLock::new();

fn lexicon() -> &'static LexiconData {
    LEXICON.get_or_init(|| {
        let mut en_words: Vec<&'static str> = EN_WORDS_RAW
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        en_words.sort_unstable();
        en_words.dedup();
        let en_set: HashSet<&'static str> = en_words.iter().copied().collect();

        let mut th_words: Vec<&'static str> = TH_WORDS_RAW
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        th_words.sort_unstable();
        th_words.dedup();
        let th_set: HashSet<&'static str> = th_words.iter().copied().collect();
        let max_th_chars = th_words
            .iter()
            .map(|w| w.chars().count())
            .max()
            .unwrap_or(0);

        LexiconData {
            en_words,
            en_set,
            th_words,
            th_set,
            max_th_chars,
        }
    })
}

/// Returns `true` if `word` is in the built-in English lexicon (case-insensitive ASCII lookup).
#[must_use]
pub fn is_english_word(word: &str) -> bool {
    let trimmed = word.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return false;
    }

    let lex = lexicon();
    if trimmed.bytes().all(|b| !b.is_ascii_uppercase()) {
        lex.en_set.contains(trimmed)
    } else {
        let lower = trimmed.to_ascii_lowercase();
        lex.en_set.contains(lower.as_str())
    }
}

/// Returns `true` if `word` is an exact entry in the built-in Thai lexicon.
#[must_use]
pub fn is_thai_word(word: &str) -> bool {
    let trimmed = word.trim();
    if trimmed.is_empty() {
        return false;
    }
    lexicon().th_set.contains(trimmed)
}

/// Returns `true` if any word in the built-in English lexicon starts with `prefix` (case-insensitive ASCII).
#[must_use]
pub fn has_english_prefix(prefix: &str) -> bool {
    let trimmed = prefix.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return false;
    }

    let lex = lexicon();
    let probe_owned;
    let probe = if trimmed.bytes().all(|b| !b.is_ascii_uppercase()) {
        trimmed
    } else {
        probe_owned = trimmed.to_ascii_lowercase();
        probe_owned.as_str()
    };

    let idx = lex.en_words.partition_point(|w| *w < probe);
    lex.en_words.get(idx).is_some_and(|w| w.starts_with(probe))
}

/// Returns `true` if any word in the built-in Thai lexicon starts with `prefix`.
#[must_use]
pub fn has_thai_prefix(prefix: &str) -> bool {
    let trimmed = prefix.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lex = lexicon();
    let idx = lex.th_words.partition_point(|w| *w < trimmed);
    lex.th_words
        .get(idx)
        .is_some_and(|w| w.starts_with(trimmed))
}

/// Returns `true` if `word` is a known Thai word or can be segmented into known Thai words.
///
/// Uses dynamic programming over Unicode character boundaries so compound Thai words
/// without spaces (e.g., `สวัสดีครับ`, `ขอบคุณมาก`) are recognized accurately.
#[must_use]
pub fn is_thai_compound(word: &str) -> bool {
    let trimmed = word.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lex = lexicon();
    if lex.th_set.contains(trimmed) {
        return true;
    }

    let mut boundaries: Vec<usize> = trimmed.char_indices().map(|(idx, _)| idx).collect();
    let char_count = boundaries.len();
    if char_count < 2 {
        return false;
    }
    boundaries.push(trimmed.len());

    let mut dp = vec![false; char_count + 1];
    dp[0] = true;

    for i in 0..char_count {
        if !dp[i] {
            continue;
        }
        let max_j = char_count.min(i + lex.max_th_chars);
        // Require segments of at least 2 characters so stray consonants never falsely match.
        for j in (i + 2)..=max_j {
            if !dp[j] {
                let slice = &trimmed[boundaries[i]..boundaries[j]];
                if lex.th_set.contains(slice) {
                    dp[j] = true;
                }
            }
        }
        if dp[char_count] {
            return true;
        }
    }

    dp[char_count]
}

/// Returns the `(english_count, thai_count)` sizes of the built-in lexicons.
#[must_use]
pub fn counts() -> (usize, usize) {
    let lex = lexicon();
    (lex.en_words.len(), lex.th_words.len())
}

/// Searches the built-in English and Thai lexicons for UI browsing.
///
/// Prefix matches are returned before substring matches. An empty query returns
/// a balanced sample from both lexicons up to `limit`.
#[must_use]
pub fn search(query: &str, limit: usize) -> Vec<(&'static str, LayoutId)> {
    if limit == 0 {
        return Vec::new();
    }

    let lex = lexicon();
    let trimmed = query.trim();

    if trimmed.is_empty() {
        let mut results = Vec::with_capacity(limit);
        let en_limit = limit / 2 + limit % 2;
        for &w in lex.en_words.iter().take(en_limit) {
            results.push((w, LayoutId::EnUs));
        }
        for &w in lex.th_words.iter().take(limit - results.len()) {
            results.push((w, LayoutId::ThKedmanee));
        }
        return results;
    }

    if trimmed.is_ascii() {
        let lower = trimmed.to_ascii_lowercase();
        search_slice(&lex.en_words, &lower, LayoutId::EnUs, limit)
    } else {
        search_slice(&lex.th_words, trimmed, LayoutId::ThKedmanee, limit)
    }
}

fn search_slice(
    words: &[&'static str],
    needle: &str,
    layout: LayoutId,
    limit: usize,
) -> Vec<(&'static str, LayoutId)> {
    let mut results = Vec::with_capacity(limit);

    for &w in words {
        if w.starts_with(needle) {
            results.push((w, layout));
            if results.len() >= limit {
                return results;
            }
        }
    }

    for &w in words {
        if !w.starts_with(needle) && w.contains(needle) {
            results.push((w, layout));
            if results.len() >= limit {
                return results;
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexicon_counts_meet_targets() {
        let (en_count, th_count) = counts();
        assert!(
            en_count >= 3000,
            "expected >= 3000 EN words, got {en_count}"
        );
        assert!(
            th_count >= 1500,
            "expected >= 1500 TH words, got {th_count}"
        );
    }

    #[test]
    fn english_lookup_is_case_insensitive_and_covers_slang_and_dev() {
        for word in [
            "hello", "Hello", "HELLO", "thank", "ok", "lol", "brb", "thx", "api", "git", "sql",
            "json", "rust", "code", "app", "server", "client", "docker", "npm", "cargo",
        ] {
            assert!(is_english_word(word), "expected EN word: {word}");
        }
        assert!(!is_english_word("l;ylfu"));
        assert!(!is_english_word("สวัสดี"));
        assert!(!is_english_word(""));
    }

    #[test]
    fn prefix_checks_match_valid_prefixes_and_reject_gibberish() {
        assert!(has_english_prefix("hel"));
        assert!(has_english_prefix("HEL"));
        assert!(has_english_prefix("wor"));
        assert!(has_english_prefix("hello"));
        assert!(!has_english_prefix("l;y"));
        assert!(!has_english_prefix("zxq"));
        assert!(!has_english_prefix(""));

        assert!(has_thai_prefix("สวั"));
        assert!(has_thai_prefix("สวัส"));
        assert!(has_thai_prefix("สวัสดี"));
        assert!(has_thai_prefix("ขอบ"));
        assert!(!has_thai_prefix("้ำส"));
        assert!(!has_thai_prefix(""));
    }

    #[test]
    fn thai_lookup_and_compound_segmentation() {
        for word in [
            "ครับ",
            "ค่ะ",
            "นะ",
            "จ้า",
            "ไหม",
            "สวัสดี",
            "ขอบคุณ",
            "ขอโทษ",
            "ไม่เป็นไร",
            "โอเค",
            "โปรแกรม",
            "ภาษา",
            "ไทย",
            "อังกฤษ",
        ] {
            assert!(is_thai_word(word), "expected TH word: {word}");
            assert!(is_thai_compound(word), "expected TH compound: {word}");
        }

        // Multi-word compounds without spaces
        assert!(is_thai_compound("สวัสดีครับ"));
        assert!(is_thai_compound("ขอบคุณมาก"));
        assert!(is_thai_compound("ขอบคุณมากครับ"));
        assert!(is_thai_compound("ไม่เป็นไรนะ"));

        // Mistyped EN->TH gibberish must not match
        assert!(!is_thai_compound("ฟหกด"));
        assert!(!is_thai_compound("้ำสสน"));
        assert!(!is_thai_compound(""));
    }

    #[test]
    fn search_returns_prefix_matches_first() {
        let en_hits = search("car", 5);
        assert_ne!(en_hits.len(), 0);
        assert!(en_hits.len() <= 5);
        assert!(
            en_hits
                .iter()
                .all(|(w, layout)| *layout == LayoutId::EnUs && w.contains("car"))
        );
        assert!(en_hits[0].0.starts_with("car"));

        let th_hits = search("สวัส", 5);
        assert_ne!(th_hits.len(), 0);
        assert!(
            th_hits
                .iter()
                .any(|(w, layout)| *w == "สวัสดี" && *layout == LayoutId::ThKedmanee)
        );

        assert_eq!(search("hello", 0).len(), 0);
        assert_ne!(search("", 6).len(), 0);
    }
}
