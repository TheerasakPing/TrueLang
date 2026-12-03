//! Smart layout detection using Thai and English linguistic validity heuristics.

use crate::models::{LayoutId, SwitchSensitivity};

use super::keymap::convert_text;
use super::lexicon;

/// Returns `true` if `token` is a number, URL, email, or file path that must not be converted.
#[must_use]
pub fn is_ignored_token(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return true;
    }

    if is_url(trimmed) || is_email(trimmed) || is_file_path(trimmed) || is_numeric(trimmed) {
        return true;
    }

    false
}

/// Returns `true` if `word` looks like a developer / IDE / CLI token that should not be auto-converted.
///
/// Detects `camelCase`, `PascalCase` with internal uppercase, `snake_case`, `SCREAMING_SNAKE`,
/// CLI flags (`--release`, `-v`), path/namespace/method/macro tokens (`std::mem`, `foo.bar`,
/// `println!`), and hex/binary/octal literals (`0x1A`).
#[must_use]
pub fn is_code_token(word: &str) -> bool {
    let trimmed = word.trim();
    if trimmed.len() < 2 || !trimmed.is_ascii() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }

    is_hex_or_radix_literal(trimmed)
        || is_cli_flag(trimmed)
        || is_snake_or_screaming_snake(trimmed)
        || is_namespace_or_method_or_macro(trimmed)
        || is_camel_or_pascal_code_ident(trimmed)
}

fn is_ascii_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_hex_or_radix_literal(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_hexdigit() || c == '_')
            && rest.chars().any(|c| c.is_ascii_hexdigit());
    }
    if let Some(rest) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        return !rest.is_empty()
            && rest.chars().all(|c| matches!(c, '0' | '1' | '_'))
            && rest.chars().any(|c| matches!(c, '0' | '1'));
    }
    if let Some(rest) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        return !rest.is_empty()
            && rest.chars().all(|c| matches!(c, '0'..='7' | '_'))
            && rest.chars().any(|c| matches!(c, '0'..='7'));
    }
    false
}

fn is_cli_flag(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("--") {
        return !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && rest.chars().any(|c| c.is_ascii_alphabetic());
    }
    if let Some(rest) = s.strip_prefix('-') {
        return (1..=3).contains(&rest.len())
            && rest.chars().all(|c| c.is_ascii_alphanumeric())
            && rest.chars().any(|c| c.is_ascii_alphabetic());
    }
    false
}

fn is_snake_or_screaming_snake(s: &str) -> bool {
    s.contains('_')
        && s.chars().any(|c| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_namespace_or_method_or_macro(s: &str) -> bool {
    if s.contains("::") {
        let parts: Vec<&str> = s.split("::").collect();
        return parts.len() >= 2
            && parts.iter().all(|part| {
                let clean = part.strip_suffix("()").unwrap_or(part);
                is_ascii_ident(clean)
            });
    }

    if let Some(stem) = s.strip_suffix('!') {
        return stem.len() >= 2
            && stem.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && stem
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    }

    if s.contains('.') {
        let parts: Vec<&str> = s.split('.').collect();
        return parts.len() >= 2
            && parts.iter().enumerate().all(|(idx, part)| {
                let clean = if idx + 1 == parts.len() {
                    part.strip_suffix("()").unwrap_or(part)
                } else {
                    part
                };
                is_ascii_ident(clean)
            });
    }

    if let Some((lhs, rhs)) = s.split_once("->").or_else(|| s.split_once("=>")) {
        return !lhs.is_empty() && !rhs.is_empty();
    }

    if let Some(stem) = s.strip_suffix("()") {
        return is_ascii_ident(stem);
    }

    false
}

fn is_camel_or_pascal_code_ident(s: &str) -> bool {
    if !s.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }

    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }

    if first.is_ascii_lowercase() {
        let mut saw_upper = false;
        let mut lower_before_upper = 1usize;
        let mut lower_after_upper = false;

        for ch in chars {
            if ch.is_ascii_uppercase() {
                saw_upper = true;
            } else if ch.is_ascii_lowercase() {
                if saw_upper {
                    lower_after_upper = true;
                } else {
                    lower_before_upper += 1;
                }
            }
        }

        saw_upper && (lower_after_upper || lower_before_upper >= 2)
    } else {
        let mut saw_lower = false;
        let mut saw_internal_upper = false;

        for ch in chars {
            if ch.is_ascii_lowercase() {
                saw_lower = true;
            } else if ch.is_ascii_uppercase() {
                saw_internal_upper = true;
            }
        }

        saw_lower && saw_internal_upper
    }
}

/// Infers the most likely intended layout for a mistyped token, or `None` if already valid/ambiguous.
#[must_use]
pub fn detect_intended_layout(token: &str, thai_layout: LayoutId) -> Option<LayoutId> {
    let trimmed = token.trim();
    if is_ignored_token(trimmed) || trimmed.chars().count() < 2 {
        return None;
    }

    let thai_target = match thai_layout {
        LayoutId::EnUs => LayoutId::ThKedmanee,
        other => other,
    };

    let has_thai = trimmed.chars().any(is_thai_char);

    if has_thai {
        let core = trim_trailing_punct(trimmed);
        if lexicon::is_thai_compound(core) {
            return None;
        }

        let thai_score = score_thai(trimmed);
        let converted_en = convert_text(trimmed, thai_target, LayoutId::EnUs);
        let en_score = score_english(&converted_en);

        if en_score > 0.5 && en_score > thai_score + 1.5 {
            return Some(LayoutId::EnUs);
        }
        None
    } else if trimmed.is_ascii() {
        let core = trim_trailing_punct(trimmed);
        if lexicon::is_english_word(core) {
            return None;
        }

        let en_score = score_english(trimmed);
        let converted_th = convert_text(trimmed, LayoutId::EnUs, thai_target);
        let thai_score = score_thai(&converted_th);

        if thai_score > 0.5 && thai_score > en_score + 1.5 {
            return Some(thai_target);
        }
        None
    } else {
        None
    }
}

/// Cycles the case of ASCII letters in `text`:
/// - all-lowercase -> `UPPERCASE`
/// - all-uppercase -> `Title Case`
/// - otherwise -> `lowercase`
///
/// Non-ASCII characters (including Thai) are preserved unchanged.
#[must_use]
pub fn cycle_text_case(text: &str) -> String {
    let mut has_ascii_alpha = false;
    let mut all_lower = true;
    let mut all_upper = true;

    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            has_ascii_alpha = true;
            if ch.is_ascii_uppercase() {
                all_lower = false;
            }
            if ch.is_ascii_lowercase() {
                all_upper = false;
            }
        }
    }

    if !has_ascii_alpha {
        return text.to_string();
    }

    if all_lower {
        return text
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphabetic() {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect();
    }

    if all_upper {
        let mut out = String::with_capacity(text.len());
        let mut at_word_start = true;
        for ch in text.chars() {
            if ch.is_ascii_alphabetic() {
                if at_word_start {
                    out.push(ch.to_ascii_uppercase());
                    at_word_start = false;
                } else {
                    out.push(ch.to_ascii_lowercase());
                }
            } else {
                out.push(ch);
                if ch.is_whitespace() || (!ch.is_alphanumeric() && ch != '\'') {
                    at_word_start = true;
                } else if ch.is_ascii_digit() {
                    at_word_start = false;
                }
            }
        }
        return out;
    }

    text.chars()
        .map(|ch| {
            if ch.is_ascii_alphabetic() {
                ch.to_ascii_lowercase()
            } else {
                ch
            }
        })
        .collect()
}

/// Infers the intended layout while typing mid-word using the configured [`SwitchSensitivity`].
#[must_use]
pub fn detect_intended_layout_mid_word_with_sensitivity(
    token: &str,
    current_layout: LayoutId,
    thai_layout: LayoutId,
    sensitivity: SwitchSensitivity,
) -> Option<LayoutId> {
    let trimmed = token.trim();
    let min_len = match sensitivity {
        SwitchSensitivity::Conservative => 4,
        SwitchSensitivity::Balanced => 3,
        SwitchSensitivity::Aggressive => 2,
    };
    if is_ignored_token(trimmed) || trimmed.chars().count() < min_len {
        return None;
    }

    let thai_target = match thai_layout {
        LayoutId::EnUs => LayoutId::ThKedmanee,
        other => other,
    };

    if current_layout == LayoutId::EnUs {
        if !trimmed.is_ascii() {
            return None;
        }
        if lexicon::is_english_word(trimmed)
            || lexicon::has_english_prefix(trimmed)
            || is_english_contraction_prefix(trimmed)
        {
            return None;
        }

        let en_score = score_english(trimmed);
        let converted_th = convert_text(trimmed, LayoutId::EnUs, thai_target);
        let thai_score = score_thai(&converted_th);

        if lexicon::is_thai_compound(&converted_th) && thai_score > en_score + 1.5 {
            return Some(thai_target);
        }

        match sensitivity {
            SwitchSensitivity::Conservative => None,
            SwitchSensitivity::Balanced => {
                if lexicon::has_thai_prefix(&converted_th)
                    && has_en_wrong_layout_signal(trimmed)
                    && thai_score > en_score + 2.5
                {
                    return Some(thai_target);
                }
                None
            }
            SwitchSensitivity::Aggressive => {
                if ((lexicon::has_thai_prefix(&converted_th)
                    || has_en_wrong_layout_signal(trimmed))
                    && thai_score > en_score + 2.0)
                    || (lexicon::has_thai_prefix(&converted_th)
                        && has_en_wrong_layout_signal(trimmed)
                        && thai_score > en_score + 1.2)
                {
                    return Some(thai_target);
                }
                None
            }
        }
    } else {
        if !trimmed.chars().any(is_thai_char) {
            return None;
        }
        if lexicon::is_thai_compound(trimmed) || lexicon::has_thai_prefix(trimmed) {
            return None;
        }

        let thai_score = score_thai(trimmed);
        let converted_en = convert_text(trimmed, current_layout, LayoutId::EnUs);
        let en_score = score_english(&converted_en);

        if lexicon::is_english_word(&converted_en) && en_score > thai_score + 1.5 {
            return Some(LayoutId::EnUs);
        }

        match sensitivity {
            SwitchSensitivity::Conservative => None,
            SwitchSensitivity::Balanced => {
                if lexicon::has_english_prefix(&converted_en)
                    && has_thai_wrong_layout_signal(trimmed)
                    && en_score > thai_score + 2.5
                {
                    return Some(LayoutId::EnUs);
                }
                None
            }
            SwitchSensitivity::Aggressive => {
                if ((lexicon::has_english_prefix(&converted_en)
                    || has_thai_wrong_layout_signal(trimmed))
                    && en_score > thai_score + 2.0)
                    || (lexicon::has_english_prefix(&converted_en)
                        && has_thai_wrong_layout_signal(trimmed)
                        && en_score > thai_score + 1.2)
                {
                    return Some(LayoutId::EnUs);
                }
                None
            }
        }
    }
}

fn is_english_contraction_prefix(s: &str) -> bool {
    let Some((head, tail)) = s.split_once('\'') else {
        return false;
    };
    if head.is_empty()
        || !head.chars().all(|c| c.is_ascii_alphabetic())
        || !tail.chars().all(|c| c.is_ascii_alphabetic())
    {
        return false;
    }

    let head_lower = head.to_ascii_lowercase();
    let valid_head = lexicon::is_english_word(&head_lower)
        || matches!(
            head_lower.as_str(),
            "don"
                | "doesn"
                | "didn"
                | "isn"
                | "aren"
                | "wasn"
                | "weren"
                | "hasn"
                | "haven"
                | "hadn"
                | "wouldn"
                | "couldn"
                | "shouldn"
                | "mustn"
                | "shan"
        );
    if !valid_head {
        return false;
    }

    let tail_lower = tail.to_ascii_lowercase();
    tail_lower.is_empty()
        || matches!(
            tail_lower.as_str(),
            "s" | "t" | "d" | "m" | "r" | "re" | "v" | "ve" | "l" | "ll"
        )
}

fn has_en_wrong_layout_signal(s: &str) -> bool {
    s.chars()
        .any(|ch| matches!(ch, ';' | '[' | ']' | '\'' | '\\' | '/' | ',' | '.'))
        || score_english(s) < 0.0
}

fn has_thai_wrong_layout_signal(s: &str) -> bool {
    let mut prev: Option<char> = None;
    for (idx, ch) in s.chars().enumerate() {
        if !is_thai_char(ch) || ('\u{0E50}'..='\u{0E59}').contains(&ch) {
            return true;
        }
        if idx == 0 && (is_thai_combining_mark(ch) || is_thai_post_vowel(ch)) {
            return true;
        }
        if let Some(p) = prev {
            if is_thai_leading_vowel(ch) && is_thai_leading_vowel(p) {
                return true;
            }
            if is_thai_combining_mark(ch) {
                let valid = is_thai_consonant(p)
                    || (is_thai_combining_mark(p)
                        && (is_thai_tone_mark(ch) || ch == '\u{0E4C}')
                        && !is_thai_tone_mark(p));
                if !valid {
                    return true;
                }
            }
            if is_thai_post_vowel(ch) && !(is_thai_consonant(p) || is_thai_tone_mark(p)) {
                return true;
            }
        }
        prev = Some(ch);
    }
    score_thai(s) < 0.0
}

fn trim_trailing_punct(s: &str) -> &str {
    s.trim_end_matches(['.', ',', '!', '?', ':', ';'])
}

fn is_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("www.")
        || lower.contains("://")
}

fn is_email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && s.chars().all(|c| c.is_ascii() && !c.is_whitespace())
}

fn is_file_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    // Windows drive-letter path: e.g. C:\foo or D:/bar
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }

    // UNC path or relative dot-slash path
    if s.starts_with("\\\\") || s.starts_with("./") || s.starts_with("../") || s.starts_with("~/") {
        return true;
    }

    // Unix-style absolute path with ASCII segments (avoid false positives on Thai '/' from key '2')
    if s.starts_with('/') && s.len() > 2 && s[1..].contains('/') && s.is_ascii() {
        return true;
    }

    false
}

fn is_numeric(s: &str) -> bool {
    let mut has_digit = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() || ('\u{0E50}'..='\u{0E59}').contains(&ch) {
            has_digit = true;
        } else if !matches!(
            ch,
            '+' | '-' | ',' | '.' | '%' | '$' | '€' | '£' | '฿' | ':'
        ) {
            return false;
        }
    }
    has_digit
}

const fn is_thai_char(ch: char) -> bool {
    matches!(ch, '\u{0E01}'..='\u{0E5B}')
}

const fn is_thai_consonant(ch: char) -> bool {
    matches!(ch, '\u{0E01}'..='\u{0E2E}')
}

const fn is_thai_leading_vowel(ch: char) -> bool {
    matches!(ch, '\u{0E40}'..='\u{0E44}')
}

const fn is_thai_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0E31}'
            | '\u{0E34}'..='\u{0E3A}'
            | '\u{0E47}'..='\u{0E4E}'
    )
}

const fn is_thai_tone_mark(ch: char) -> bool {
    matches!(ch, '\u{0E48}'..='\u{0E4B}')
}

const fn is_thai_post_vowel(ch: char) -> bool {
    matches!(ch, '\u{0E30}' | '\u{0E32}' | '\u{0E33}' | '\u{0E45}')
}

const fn is_common_thai_consonant(ch: char) -> bool {
    matches!(
        ch,
        'ก' | 'ข'
            | 'ค'
            | 'ง'
            | 'จ'
            | 'ช'
            | 'ด'
            | 'ต'
            | 'ถ'
            | 'ท'
            | 'น'
            | 'บ'
            | 'ป'
            | 'ผ'
            | 'พ'
            | 'ฟ'
            | 'ม'
            | 'ย'
            | 'ร'
            | 'ล'
            | 'ว'
            | 'ส'
            | 'ห'
            | 'อ'
    )
}

const fn is_obsolete_thai_consonant(ch: char) -> bool {
    matches!(ch, 'ฃ' | 'ฅ' | 'ฦ' | 'ฌ' | 'ฏ' | 'ฐ' | 'ฑ' | 'ฒ')
}

/// Scores how linguistically valid `s` is as Thai text.
#[must_use]
pub fn score_thai(s: &str) -> f32 {
    if s.is_empty() {
        return -10.0;
    }

    let mut score = 0.0_f32;
    let mut prev: Option<char> = None;
    let mut has_consonant = false;
    let mut thai_count = 0usize;
    let mut total_count = 0usize;

    for (idx, ch) in s.chars().enumerate() {
        total_count += 1;

        if !is_thai_char(ch) {
            if matches!(ch, '.' | ',' | '!' | '?' | '"' | '(' | ')' | '-') {
                score -= 0.5;
            } else {
                score -= 4.0;
            }
            prev = Some(ch);
            continue;
        }

        thai_count += 1;

        // Thai digits mixed into a word are usually mistyped shifted keys.
        if ('\u{0E50}'..='\u{0E59}').contains(&ch) {
            score -= 3.5;
            prev = Some(ch);
            continue;
        }

        // Combining marks, tone marks, and post-vowels cannot start a word.
        if idx == 0 && (is_thai_combining_mark(ch) || is_thai_post_vowel(ch)) {
            score -= 8.0;
            prev = Some(ch);
            continue;
        }

        if is_thai_consonant(ch) {
            has_consonant = true;
            if is_common_thai_consonant(ch) {
                score += 0.75;
            } else if is_obsolete_thai_consonant(ch) {
                score -= 1.0;
            } else {
                score += 0.4;
            }

            if let Some(p) = prev
                && is_thai_leading_vowel(p)
            {
                score += 0.8;
            }
        } else if is_thai_leading_vowel(ch) {
            score += 0.6;
            if let Some(p) = prev
                && is_thai_leading_vowel(p)
            {
                // Consecutive leading vowels like เแ are invalid.
                score -= 6.0;
            }
        } else if is_thai_combining_mark(ch) {
            match prev {
                Some(p) if is_thai_consonant(p) => score += 0.65,
                Some(p) if is_thai_combining_mark(p) => {
                    // Above/below vowel followed by tone mark or thanthakhat is valid (e.g. ี้, ิ์).
                    if (is_thai_tone_mark(ch) || ch == '\u{0E4C}') && !is_thai_tone_mark(p) {
                        score += 0.5;
                    } else {
                        // Consecutive tone marks or double vowels are invalid.
                        score -= 6.5;
                    }
                }
                _ => {
                    // Combining mark after leading vowel or non-Thai char is invalid.
                    score -= 6.5;
                }
            }
        } else if is_thai_post_vowel(ch) {
            match prev {
                Some(p) if is_thai_consonant(p) || is_thai_tone_mark(p) => score += 0.65,
                _ => score -= 5.0,
            }
        }

        prev = Some(ch);
    }

    // Trailing leading-vowel with no following consonant cannot end a Thai word.
    if let Some(last) = prev
        && is_thai_leading_vowel(last)
    {
        score -= 5.0;
    }

    if !has_consonant {
        score -= 6.0;
    }

    if thai_count == total_count && thai_count >= 2 {
        score += 1.0;
    }

    let core = trim_trailing_punct(s.trim());
    if lexicon::is_thai_word(core) {
        score += 8.0;
    } else if lexicon::is_thai_compound(core) {
        score += 6.0;
    }

    score
}

/// Scores how linguistically valid `s` is as English text.
#[must_use]
pub fn score_english(s: &str) -> f32 {
    if s.is_empty() || !s.is_ascii() {
        return -10.0;
    }

    let mut score = 0.0_f32;
    let mut alpha_count = 0usize;
    let mut vowel_count = 0usize;
    let mut consecutive_consonants = 0usize;
    let mut max_consonant_run = 0usize;

    let chars: Vec<char> = s.chars().collect();
    let len = chars.len();

    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_alphabetic() {
            alpha_count += 1;
            let lower = ch.to_ascii_lowercase();
            if matches!(lower, 'a' | 'e' | 'i' | 'o' | 'u' | 'y') {
                vowel_count += 1;
                consecutive_consonants = 0;
            } else {
                consecutive_consonants += 1;
                max_consonant_run = max_consonant_run.max(consecutive_consonants);
            }
            score += 0.85;
        } else if ch == '\'' && idx > 0 && idx + 1 < len && chars[idx - 1].is_ascii_alphabetic() {
            // Contraction/possessive apostrophe inside a word (e.g. don't, it's).
            score += 0.2;
        } else if matches!(ch, '.' | ',' | '!' | '?' | ':' | ';') && idx + 1 == len {
            // Trailing punctuation at end of word.
            score += 0.1;
        } else if ch == '-' && idx > 0 && idx + 1 < len {
            score += 0.1;
        } else {
            // Mid-word punctuation or symbols like `;`, `[`, `]`, `/`, `\`, `=`.
            score -= 4.5;
        }
    }

    if alpha_count == 0 {
        return -8.0;
    }

    if alpha_count >= 3 && vowel_count == 0 {
        score -= 5.0;
    } else if alpha_count >= 2 && vowel_count > 0 {
        score += 0.8;
    }

    if max_consonant_run >= 5 {
        score -= 4.0;
    } else if max_consonant_run == 4 {
        score -= 1.5;
    }

    // Score common English bigrams on lowercase letters.
    let lower_ascii: String = chars
        .iter()
        .filter(|c| c.is_ascii_alphabetic())
        .map(char::to_ascii_lowercase)
        .collect();

    for pair in lower_ascii.as_bytes().windows(2) {
        if is_common_english_bigram(pair) {
            score += 0.7;
        }
    }

    let core = trim_trailing_punct(s.trim());
    if lexicon::is_english_word(core) {
        score += 8.0;
    }

    score
}

fn is_common_english_bigram(pair: &[u8]) -> bool {
    matches!(
        pair,
        b"th"
            | b"he"
            | b"in"
            | b"er"
            | b"an"
            | b"re"
            | b"on"
            | b"at"
            | b"en"
            | b"nd"
            | b"ti"
            | b"es"
            | b"or"
            | b"te"
            | b"of"
            | b"ed"
            | b"is"
            | b"it"
            | b"al"
            | b"ar"
            | b"st"
            | b"to"
            | b"nt"
            | b"ng"
            | b"se"
            | b"ha"
            | b"as"
            | b"ou"
            | b"io"
            | b"le"
            | b"el"
            | b"ll"
            | b"lo"
            | b"oo"
            | b"ee"
            | b"ea"
            | b"ai"
            | b"ne"
            | b"de"
            | b"ri"
            | b"ro"
            | b"li"
            | b"ra"
            | b"co"
            | b"me"
            | b"ma"
            | b"ta"
            | b"ve"
            | b"la"
            | b"si"
            | b"ch"
            | b"sh"
            | b"wh"
            | b"pr"
            | b"tr"
            | b"ly"
            | b"hi"
            | b"ho"
            | b"wo"
            | b"wa"
            | b"we"
            | b"wi"
            | b"do"
            | b"no"
            | b"so"
            | b"go"
            | b"yo"
            | b"my"
            | b"by"
            | b"up"
            | b"us"
            | b"am"
            | b"be"
            | b"ok"
    )
}
