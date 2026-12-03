//! Core text conversion, layout detection, word-boundary auto-switch, and smart rules.

mod detector;
mod keymap;
pub mod lexicon;

pub use detector::{cycle_text_case, is_code_token};

use crate::models::{
    AppAction, Config, DictionaryEntry, DictionaryKind, LayoutId, SmartRulesConfig,
    SwitchSensitivity,
};

/// Result of inspecting a word at a boundary for auto-switching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchDecision {
    /// Keep the word as-is.
    Keep,
    /// Convert the word to `target_layout` with `replacement`.
    Convert {
        target_layout: LayoutId,
        replacement: String,
    },
    /// Expand a custom snippet trigger.
    ExpandSnippet { replacement: String },
}

/// Pure conversion and language-detection engine.
pub trait LayoutEngine: Send + Sync {
    /// Converts `input` from `from` layout to `to` layout character-by-character.
    fn convert(&self, input: &str, from: LayoutId, to: LayoutId) -> String;

    /// Infers the most likely intended layout for a mistyped token.
    fn detect_intended_layout(&self, token: &str, thai_layout: LayoutId) -> Option<LayoutId>;

    /// Evaluates a completed word at a boundary against dictionary, smart rules, and language heuristics.
    fn evaluate_word(
        &self,
        word: &str,
        current_layout: LayoutId,
        thai_layout: LayoutId,
        smart_rules: &SmartRulesConfig,
        dictionary: &[DictionaryEntry],
    ) -> SwitchDecision;
}

/// Production `TrueLang` conversion, detection, and smart-rules engine.
#[derive(Debug, Default)]
pub struct TrueLangEngine;

impl TrueLangEngine {
    /// Creates a new [`TrueLangEngine`].
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Evaluates a word with full [`Config`], per-app rules, and sentence context.
    #[must_use]
    pub fn evaluate_word_with_config(
        &self,
        word: &str,
        current_layout: LayoutId,
        config: &Config,
        active_process: Option<&str>,
        after_sentence_end: bool,
    ) -> SwitchDecision {
        if !config.auto_switch_enabled {
            return SwitchDecision::Keep;
        }

        if let Some(proc_name) = active_process
            && is_process_excluded(proc_name, &config.app_rules)
        {
            return SwitchDecision::Keep;
        }

        let decision = self.evaluate_word(
            word,
            current_layout,
            config.active_thai_layout,
            &config.smart_rules,
            &config.dictionary,
        );

        if matches!(decision, SwitchDecision::Keep)
            && after_sentence_end
            && config.smart_rules.auto_capitalize
            && current_layout == LayoutId::EnUs
            && !detector::is_ignored_token(word)
            && !(config.smart_rules.ide_smart_mode && detector::is_code_token(word))
            && let Some(capitalized) = capitalize_first_ascii(word)
        {
            return SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: capitalized,
            };
        }

        decision
    }

    /// Evaluates a word while typing mid-word (before any space/punctuation boundary).
    #[must_use]
    pub fn evaluate_mid_word_with_config(
        &self,
        word: &str,
        current_layout: LayoutId,
        config: &Config,
        active_process: Option<&str>,
    ) -> SwitchDecision {
        if !config.auto_switch_enabled || !config.smart_rules.instant_mid_word_switch {
            return SwitchDecision::Keep;
        }

        if let Some(proc_name) = active_process
            && is_process_excluded(proc_name, &config.app_rules)
        {
            return SwitchDecision::Keep;
        }

        if config.smart_rules.ide_smart_mode && detector::is_code_token(word) {
            return SwitchDecision::Keep;
        }

        self.evaluate_mid_word_with_sensitivity(
            word,
            current_layout,
            config.active_thai_layout,
            &config.dictionary,
            config.smart_rules.sensitivity,
        )
    }

    /// Evaluates a partial word mid-typing against ignore dictionary and high-confidence heuristics.
    #[must_use]
    pub fn evaluate_mid_word(
        &self,
        word: &str,
        current_layout: LayoutId,
        thai_layout: LayoutId,
        dictionary: &[DictionaryEntry],
    ) -> SwitchDecision {
        self.evaluate_mid_word_with_sensitivity(
            word,
            current_layout,
            thai_layout,
            dictionary,
            SwitchSensitivity::Balanced,
        )
    }

    /// Evaluates a partial word mid-typing with an explicit [`SwitchSensitivity`] level.
    #[must_use]
    pub fn evaluate_mid_word_with_sensitivity(
        &self,
        word: &str,
        current_layout: LayoutId,
        thai_layout: LayoutId,
        dictionary: &[DictionaryEntry],
        sensitivity: SwitchSensitivity,
    ) -> SwitchDecision {
        let min_len = match sensitivity {
            SwitchSensitivity::Conservative => 4,
            SwitchSensitivity::Balanced => 3,
            SwitchSensitivity::Aggressive => 2,
        };
        if word.trim().is_empty() || word.chars().count() < min_len {
            return SwitchDecision::Keep;
        }

        if dictionary.iter().any(|entry| {
            entry.enabled
                && entry.kind == DictionaryKind::Ignore
                && (entry.trigger.eq_ignore_ascii_case(word)
                    || entry
                        .trigger
                        .to_ascii_lowercase()
                        .starts_with(&word.to_ascii_lowercase()))
        }) {
            return SwitchDecision::Keep;
        }

        if detector::is_ignored_token(word) {
            return SwitchDecision::Keep;
        }

        if let Some(target_layout) = detector::detect_intended_layout_mid_word_with_sensitivity(
            word,
            current_layout,
            thai_layout,
            sensitivity,
        ) && target_layout != current_layout
        {
            let replacement = self.convert(word, current_layout, target_layout);
            if replacement != word {
                return SwitchDecision::Convert {
                    target_layout,
                    replacement,
                };
            }
        }

        SwitchDecision::Keep
    }
}

impl LayoutEngine for TrueLangEngine {
    fn convert(&self, input: &str, from: LayoutId, to: LayoutId) -> String {
        keymap::convert_text(input, from, to)
    }

    fn detect_intended_layout(&self, token: &str, thai_layout: LayoutId) -> Option<LayoutId> {
        detector::detect_intended_layout(token, thai_layout)
    }

    fn evaluate_word(
        &self,
        word: &str,
        current_layout: LayoutId,
        thai_layout: LayoutId,
        smart_rules: &SmartRulesConfig,
        dictionary: &[DictionaryEntry],
    ) -> SwitchDecision {
        if word.trim().is_empty() {
            return SwitchDecision::Keep;
        }

        for entry in dictionary.iter().filter(|e| e.enabled) {
            match entry.kind {
                DictionaryKind::Ignore if entry.trigger.eq_ignore_ascii_case(word) => {
                    return SwitchDecision::Keep;
                }
                DictionaryKind::Snippet if entry.trigger == word => {
                    if let Some(replacement) = &entry.replacement {
                        return SwitchDecision::ExpandSnippet {
                            replacement: replacement.clone(),
                        };
                    }
                }
                DictionaryKind::CustomMapping if entry.trigger == word => {
                    if let Some(replacement) = &entry.replacement {
                        return SwitchDecision::Convert {
                            target_layout: current_layout,
                            replacement: replacement.clone(),
                        };
                    }
                }
                _ => {}
            }
        }

        if detector::is_ignored_token(word) {
            return SwitchDecision::Keep;
        }

        if smart_rules.fix_capslock_inversion
            && current_layout == LayoutId::EnUs
            && let Some(fixed) = fix_capslock_inversion(word)
        {
            return SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: fixed,
            };
        }

        if smart_rules.ide_smart_mode && detector::is_code_token(word) {
            return SwitchDecision::Keep;
        }

        if let Some(target_layout) = self.detect_intended_layout(word, thai_layout)
            && target_layout != current_layout
        {
            let replacement = self.convert(word, current_layout, target_layout);
            if replacement != word {
                return SwitchDecision::Convert {
                    target_layout,
                    replacement,
                };
            }
        }

        SwitchDecision::Keep
    }
}

fn is_process_excluded(process_name: &str, app_rules: &[crate::models::AppRule]) -> bool {
    app_rules.iter().any(|rule| {
        rule.enabled
            && rule.process_name.eq_ignore_ascii_case(process_name)
            && matches!(
                rule.action,
                AppAction::Exclude | AppAction::AutoSwitch(false)
            )
    })
}

/// Fixes accidental `CapsLock` inversion like `hELLO` -> `Hello` or `tEST` -> `Test`.
#[must_use]
fn fix_capslock_inversion(word: &str) -> Option<String> {
    let mut chars = word.chars();
    let first = chars.next()?;
    if !first.is_ascii_lowercase() {
        return None;
    }

    let mut saw_upper = false;
    for ch in chars {
        if ch.is_ascii_alphabetic() {
            if !ch.is_ascii_uppercase() {
                return None;
            }
            saw_upper = true;
        }
    }

    if !saw_upper {
        return None;
    }

    let mut result = String::with_capacity(word.len());
    let mut all_chars = word.chars();
    if let Some(head) = all_chars.next() {
        result.push(head.to_ascii_uppercase());
    }
    for ch in all_chars {
        result.push(ch.to_ascii_lowercase());
    }
    Some(result)
}

#[must_use]
fn capitalize_first_ascii(word: &str) -> Option<String> {
    let mut chars = word.chars();
    let first = chars.next()?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    let mut result = String::with_capacity(word.len());
    result.push(first.to_ascii_uppercase());
    result.extend(chars);
    Some(result)
}

/// Normalizes common Thai typography issues:
/// - Collapses doubled Sara E (`เเ`) into Sara Ae (`แ`).
/// - Deduplicates consecutive identical Thai tone/diacritic marks.
#[must_use]
pub fn normalize_thai_typography(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut prev_mark: Option<char> = None;

    while let Some(ch) = chars.next() {
        if ch == '\u{0E40}' && chars.peek() == Some(&'\u{0E40}') {
            chars.next();
            result.push('\u{0E41}');
            prev_mark = None;
            continue;
        }

        let is_dedup_mark = matches!(
            ch,
            '่' | '้' | '๊' | '๋' | '์' | 'ั' | 'ิ' | 'ี' | 'ึ' | 'ื' | 'ุ' | 'ู'
        );
        if is_dedup_mark {
            if prev_mark == Some(ch) {
                continue;
            }
            prev_mark = Some(ch);
        } else {
            prev_mark = None;
        }

        result.push(ch);
    }

    result
}

/// Toggles digits between Thai (`๐..๙`) and ASCII (`0..9`).
///
/// Converts Thai digits to ASCII if any Thai digits are present; otherwise converts ASCII digits to Thai.
#[must_use]
pub fn toggle_thai_digits(text: &str) -> String {
    let has_thai_digit = text.chars().any(|ch| matches!(ch, '๐'..='๙'));

    text.chars()
        .map(|ch| {
            if has_thai_digit {
                if ('๐'..='๙').contains(&ch) {
                    let offset = (ch as u32) - ('๐' as u32);
                    char::from_u32(('0' as u32) + offset).unwrap_or(ch)
                } else {
                    ch
                }
            } else if ch.is_ascii_digit() {
                let offset = (ch as u32) - ('0' as u32);
                char::from_u32(('๐' as u32) + offset).unwrap_or(ch)
            } else {
                ch
            }
        })
        .collect()
}

/// Expands dynamic snippet variables (`{date}`, `{time}`, `{datetime}`, `{clipboard}`).
#[must_use]
pub fn expand_snippet_variables(template: &str, clipboard: Option<&str>) -> String {
    let now = chrono::Local::now();
    let date = now.format("%Y-%m-%d").to_string();
    let time = now.format("%H:%M").to_string();
    let datetime = now.format("%Y-%m-%d %H:%M").to_string();

    template
        .replace("{datetime}", &datetime)
        .replace("{date}", &date)
        .replace("{time}", &time)
        .replace("{clipboard}", clipboard.unwrap_or(""))
}

/// Returns `true` when the active process or window title indicates a sensitive context
/// (password managers, UAC consent, or private browsing / credential prompts).
#[must_use]
pub fn is_sensitive_context(process_name: &str, window_title: &str) -> bool {
    const SENSITIVE_PROCESSES: [&str; 8] = [
        "1password",
        "bitwarden",
        "keepass",
        "keepassxc",
        "lastpass",
        "dashlane",
        "enpass",
        "consent.exe",
    ];
    const SENSITIVE_TITLES: [&str; 6] = [
        "password",
        "passphrase",
        "inprivate",
        "incognito",
        "private browsing",
        "enter pin",
    ];

    let proc_lower = process_name.to_ascii_lowercase();
    if SENSITIVE_PROCESSES
        .iter()
        .any(|needle| proc_lower.contains(needle))
    {
        return true;
    }

    let title_lower = window_title.to_ascii_lowercase();
    SENSITIVE_TITLES
        .iter()
        .any(|needle| title_lower.contains(needle))
}

/// Returns starter per-application layout and exclusion rules.
#[must_use]
pub fn recommended_app_rules() -> Vec<crate::models::AppRule> {
    let entries = [
        ("Code.exe", AppAction::ForceLayout(LayoutId::EnUs)),
        (
            "WindowsTerminal.exe",
            AppAction::ForceLayout(LayoutId::EnUs),
        ),
        ("powershell.exe", AppAction::ForceLayout(LayoutId::EnUs)),
        ("LINE.exe", AppAction::AutoSwitch(true)),
        ("WINWORD.EXE", AppAction::AutoSwitch(true)),
        ("KeePassXC.exe", AppAction::Exclude),
        ("Bitwarden.exe", AppAction::Exclude),
        ("1Password.exe", AppAction::Exclude),
    ];

    entries
        .into_iter()
        .map(|(process_name, action)| crate::models::AppRule {
            process_name: String::from(process_name),
            action,
            enabled: true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppRule;

    fn engine() -> TrueLangEngine {
        TrueLangEngine::new()
    }

    fn pro_config() -> Config {
        Config {
            auto_switch_enabled: true,
            ..Config::default()
        }
    }

    #[test]
    fn kedmanee_bidirectional_conversion() {
        let eng = engine();
        assert_eq!(
            eng.convert("l;ylfu", LayoutId::EnUs, LayoutId::ThKedmanee),
            "สวัสดี"
        );
        assert_eq!(
            eng.convert("สวัสดี", LayoutId::ThKedmanee, LayoutId::EnUs),
            "l;ylfu"
        );
        assert_eq!(
            eng.convert("้ำสสน", LayoutId::ThKedmanee, LayoutId::EnUs),
            "hello"
        );
        assert_eq!(
            eng.convert("hello", LayoutId::EnUs, LayoutId::ThKedmanee),
            "้ำสสน"
        );
    }

    #[test]
    fn kedmanee_shifted_and_number_row_roundtrip() {
        let eng = engine();
        let en = "`1234567890-=~!@#$%^&*()_+[]\\{}|;':\",./<>?";
        let th = eng.convert(en, LayoutId::EnUs, LayoutId::ThKedmanee);
        assert_eq!(eng.convert(&th, LayoutId::ThKedmanee, LayoutId::EnUs), en);
    }

    #[test]
    fn pattachote_bidirectional_and_cross_layout_roundtrip() {
        let eng = engine();
        let en = "`1234567890-=~!@#$%^&*()_+qwertyuiop[]\\QWERTYUIOP{}|asdfghjkl;'ASDFGHJKL:\"zxcvbnm,./ZXCVBNM<>?";
        let pt = eng.convert(en, LayoutId::EnUs, LayoutId::ThPattachote);
        assert_eq!(eng.convert(&pt, LayoutId::ThPattachote, LayoutId::EnUs), en);

        // Cross-layout Kedmanee <-> Pattachote via physical key
        let kd = eng.convert("hello", LayoutId::EnUs, LayoutId::ThKedmanee);
        let via_pt = eng.convert(&kd, LayoutId::ThKedmanee, LayoutId::ThPattachote);
        assert_eq!(
            eng.convert(&via_pt, LayoutId::ThPattachote, LayoutId::EnUs),
            "hello"
        );
    }

    #[test]
    fn detect_intended_layout_handles_mistyped_and_valid_words() {
        let eng = engine();
        assert_eq!(
            eng.detect_intended_layout("l;ylfu", LayoutId::ThKedmanee),
            Some(LayoutId::ThKedmanee)
        );
        assert_eq!(
            eng.detect_intended_layout("้ำสสน", LayoutId::ThKedmanee),
            Some(LayoutId::EnUs)
        );
        assert_eq!(
            eng.detect_intended_layout("wfh", LayoutId::ThKedmanee),
            Some(LayoutId::ThKedmanee)
        );

        // Valid words stay None
        assert_eq!(
            eng.detect_intended_layout("hello", LayoutId::ThKedmanee),
            None
        );
        assert_eq!(
            eng.detect_intended_layout("สวัสดี", LayoutId::ThKedmanee),
            None
        );
    }

    #[test]
    fn urls_emails_paths_and_numbers_are_ignored() {
        let eng = engine();
        let rules = SmartRulesConfig::default();

        for token in [
            "https://example.com/foo",
            "www.rust-lang.org",
            "user@example.com",
            "C:\\Users\\Admin\\file.txt",
            "/usr/local/bin",
            "12345",
            "$99.50",
            "a",
            "",
        ] {
            assert_eq!(
                eng.detect_intended_layout(token, LayoutId::ThKedmanee),
                None,
                "token {token:?} should not be detected as wrong layout"
            );
            assert_eq!(
                eng.evaluate_word(token, LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
                SwitchDecision::Keep,
                "token {token:?} should be kept"
            );
        }
    }

    #[test]
    fn evaluate_word_fixes_capslock_inversion() {
        let eng = engine();
        let rules = SmartRulesConfig::default();

        assert_eq!(
            eng.evaluate_word("hELLO", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("Hello"),
            }
        );
        assert_eq!(
            eng.evaluate_word("tEST", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("Test"),
            }
        );
        // Mixed brand casing like iPhone must not be altered
        assert_eq!(
            eng.evaluate_word("iPhone", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Keep
        );
    }

    #[test]
    fn evaluate_word_respects_dictionary_ignore_and_snippet() {
        let eng = engine();
        let rules = SmartRulesConfig::default();
        let dict = vec![
            DictionaryEntry {
                trigger: String::from("l;ylfu"),
                replacement: None,
                kind: DictionaryKind::Ignore,
                enabled: true,
            },
            DictionaryEntry {
                trigger: String::from(";brb"),
                replacement: Some(String::from("be right back")),
                kind: DictionaryKind::Snippet,
                enabled: true,
            },
            DictionaryEntry {
                trigger: String::from("myoff"),
                replacement: Some(String::from("disabled")),
                kind: DictionaryKind::Snippet,
                enabled: false,
            },
        ];

        assert_eq!(
            eng.evaluate_word(
                "l;ylfu",
                LayoutId::EnUs,
                LayoutId::ThKedmanee,
                &rules,
                &dict
            ),
            SwitchDecision::Keep
        );
        assert_eq!(
            eng.evaluate_word(";brb", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &dict),
            SwitchDecision::ExpandSnippet {
                replacement: String::from("be right back"),
            }
        );
        assert_eq!(
            eng.evaluate_word("myoff", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &dict),
            SwitchDecision::Keep
        );
    }

    #[test]
    fn evaluate_word_auto_switches_wrong_layout() {
        let eng = engine();
        let rules = SmartRulesConfig::default();

        assert_eq!(
            eng.evaluate_word("l;ylfu", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวัสดี"),
            }
        );
        assert_eq!(
            eng.evaluate_word(
                "้ำสสน",
                LayoutId::ThKedmanee,
                LayoutId::ThKedmanee,
                &rules,
                &[]
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hello"),
            }
        );
    }

    #[test]
    fn evaluate_word_with_config_checks_pro_app_rules_and_auto_capitalize() {
        let eng = engine();
        let mut cfg = pro_config();
        cfg.smart_rules.auto_capitalize = true;
        cfg.app_rules.push(AppRule {
            process_name: String::from("Code.exe"),
            action: AppAction::Exclude,
            enabled: true,
        });

        // Excluded app -> Keep
        assert_eq!(
            eng.evaluate_word_with_config("l;ylfu", LayoutId::EnUs, &cfg, Some("code.exe"), false),
            SwitchDecision::Keep
        );

        // Normal app -> auto-switch
        assert_eq!(
            eng.evaluate_word_with_config(
                "l;ylfu",
                LayoutId::EnUs,
                &cfg,
                Some("notepad.exe"),
                false
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวัสดี"),
            }
        );

        // Sentence start auto-capitalize
        assert_eq!(
            eng.evaluate_word_with_config("hello", LayoutId::EnUs, &cfg, Some("notepad.exe"), true),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("Hello"),
            }
        );

        // Disabling auto-switch keeps the raw word untouched
        cfg.auto_switch_enabled = false;
        assert_eq!(
            eng.evaluate_word_with_config(
                "l;ylfu",
                LayoutId::EnUs,
                &cfg,
                Some("notepad.exe"),
                false
            ),
            SwitchDecision::Keep
        );
    }

    #[test]
    fn lexicon_backed_detection_handles_real_thai_and_english_cases() {
        let eng = engine();
        let rules = SmartRulesConfig::default();

        // Mistyped EN -> TH
        assert_eq!(
            eng.evaluate_word("l;ylfu", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวัสดี"),
            }
        );
        // Mistyped compound TH typed in EN: "l;ylfu8iy[" -> "สวัสดีครับ"
        assert_eq!(
            eng.evaluate_word(
                "l;ylfu8iy[",
                LayoutId::EnUs,
                LayoutId::ThKedmanee,
                &rules,
                &[]
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวัสดีครับ"),
            }
        );

        // Mistyped TH -> EN
        assert_eq!(
            eng.evaluate_word(
                "้ำสสน",
                LayoutId::ThKedmanee,
                LayoutId::ThKedmanee,
                &rules,
                &[]
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hello"),
            }
        );
        assert_eq!(
            eng.evaluate_word(
                "ะ้ฟืา",
                LayoutId::ThKedmanee,
                LayoutId::ThKedmanee,
                &rules,
                &[]
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("thank"),
            }
        );

        // Known EN words (including dev/slang) and TH compounds are never auto-converted
        for en_word in ["rust", "cargo", "docker", "json", "api", "ok", "lol", "brb"] {
            assert_eq!(
                eng.evaluate_word(en_word, LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
                SwitchDecision::Keep,
                "valid EN word {en_word:?} must be kept"
            );
        }
        for th_word in ["สวัสดีครับ", "ขอบคุณมาก", "ไม่เป็นไร", "นา"]
        {
            assert_eq!(
                eng.evaluate_word(
                    th_word,
                    LayoutId::ThKedmanee,
                    LayoutId::ThKedmanee,
                    &rules,
                    &[]
                ),
                SwitchDecision::Keep,
                "valid TH word/compound {th_word:?} must be kept"
            );
        }
    }

    #[test]
    fn evaluate_mid_word_switches_high_confidence_wrong_layout_and_keeps_valid_typing() {
        let eng = engine();

        // Mid-word EN -> TH (prefix + wrong-layout symbol, and full word)
        assert_eq!(
            eng.evaluate_mid_word("l;y", LayoutId::EnUs, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวั"),
            }
        );
        assert_eq!(
            eng.evaluate_mid_word("l;ylfu", LayoutId::EnUs, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวัสดี"),
            }
        );

        // Mid-word TH -> EN (invalid Thai cluster + EN prefix, and full word)
        assert_eq!(
            eng.evaluate_mid_word("้ำส", LayoutId::ThKedmanee, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hel"),
            }
        );
        assert_eq!(
            eng.evaluate_mid_word("้ำสส", LayoutId::ThKedmanee, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hell"),
            }
        );
        assert_eq!(
            eng.evaluate_mid_word("้ำสสน", LayoutId::ThKedmanee, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hello"),
            }
        );

        // Too short (< 3 chars) must stay Keep
        assert_eq!(
            eng.evaluate_mid_word("l;", LayoutId::EnUs, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Keep
        );
        assert_eq!(
            eng.evaluate_mid_word("้ำ", LayoutId::ThKedmanee, LayoutId::ThKedmanee, &[]),
            SwitchDecision::Keep
        );

        // Normal EN typing (including contractions and prefixes) must never falsely trigger
        for en_partial in [
            "hel", "hello", "wor", "world", "don'", "don't", "it'", "it's",
        ] {
            assert_eq!(
                eng.evaluate_mid_word(en_partial, LayoutId::EnUs, LayoutId::ThKedmanee, &[]),
                SwitchDecision::Keep,
                "normal EN token {en_partial:?} must not trigger mid-word"
            );
        }

        // Normal TH typing must never falsely trigger
        for th_partial in ["สวั", "สวัส", "สวัสดี", "ขอบ", "ขอบคุณ"]
        {
            assert_eq!(
                eng.evaluate_mid_word(th_partial, LayoutId::ThKedmanee, LayoutId::ThKedmanee, &[]),
                SwitchDecision::Keep,
                "normal TH token {th_partial:?} must not trigger mid-word"
            );
        }
    }

    #[test]
    fn manoonchai_bidirectional_and_cross_layout_roundtrip() {
        let eng = engine();
        let en = "`1234567890-=~!@#$%^&*()_+qwertyuiop[]\\QWERTYUIOP{}|asdfghjkl;'ASDFGHJKL:\"zxcvbnm,./ZXCVBNM<>?";
        let mn = eng.convert(en, LayoutId::EnUs, LayoutId::ThManoonchai);
        assert_eq!(eng.convert(&mn, LayoutId::ThManoonchai, LayoutId::EnUs), en);

        // Known Thai word "สวัสดี" <-> "t;ut,m" in Manoonchai
        assert_eq!(
            eng.convert("t;ut,m", LayoutId::EnUs, LayoutId::ThManoonchai),
            "สวัสดี"
        );
        assert_eq!(
            eng.convert("สวัสดี", LayoutId::ThManoonchai, LayoutId::EnUs),
            "t;ut,m"
        );

        // Known English word "hello" <-> "อห้้ิ" in Manoonchai
        assert_eq!(
            eng.convert("hello", LayoutId::EnUs, LayoutId::ThManoonchai),
            "อห้้ิ"
        );
        assert_eq!(
            eng.convert("อห้้ิ", LayoutId::ThManoonchai, LayoutId::EnUs),
            "hello"
        );

        // Cross-layout Kedmanee <-> Manoonchai and Pattachote <-> Manoonchai via physical key
        let kd = eng.convert("hello", LayoutId::EnUs, LayoutId::ThKedmanee);
        let via_mn = eng.convert(&kd, LayoutId::ThKedmanee, LayoutId::ThManoonchai);
        assert_eq!(via_mn, "อห้้ิ");
        assert_eq!(
            eng.convert(&via_mn, LayoutId::ThManoonchai, LayoutId::ThKedmanee),
            kd
        );

        let pt = eng.convert("hello", LayoutId::EnUs, LayoutId::ThPattachote);
        let pt_to_mn = eng.convert(&pt, LayoutId::ThPattachote, LayoutId::ThManoonchai);
        assert_eq!(pt_to_mn, "อห้้ิ");
        assert_eq!(
            eng.convert(&pt_to_mn, LayoutId::ThManoonchai, LayoutId::ThPattachote),
            pt
        );
    }

    #[test]
    fn manoonchai_detect_intended_layout_and_evaluate_word() {
        let eng = engine();
        let rules = SmartRulesConfig::default();

        assert_eq!(
            eng.detect_intended_layout("t;ut,m", LayoutId::ThManoonchai),
            Some(LayoutId::ThManoonchai)
        );
        assert_eq!(
            eng.detect_intended_layout("อห้้ิ", LayoutId::ThManoonchai),
            Some(LayoutId::EnUs)
        );
        assert_eq!(
            eng.evaluate_word(
                "t;ut,m",
                LayoutId::EnUs,
                LayoutId::ThManoonchai,
                &rules,
                &[]
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThManoonchai,
                replacement: String::from("สวัสดี"),
            }
        );
        assert_eq!(
            eng.evaluate_word(
                "อห้้ิ",
                LayoutId::ThManoonchai,
                LayoutId::ThManoonchai,
                &rules,
                &[]
            ),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hello"),
            }
        );
    }

    #[test]
    fn is_code_token_detects_dev_tokens_and_ignores_normal_words() {
        for code in [
            "myVarName",
            "getUserID",
            "MyClass",
            "LayoutId",
            "user_id",
            "MAX_LEN",
            "--release",
            "-v",
            "-O2",
            "std::mem",
            "foo.bar",
            "println!",
            "0x1A",
            "0xdead_beef",
            "0b1010",
            "0o755",
        ] {
            assert!(is_code_token(code), "{code:?} should be a code token");
        }

        for non_code in [
            "",
            "a",
            "hello",
            "Hello",
            "WORLD",
            "hELLO",
            "tEST",
            "l;ylfu",
            "t;ut,m",
            "สวัสดี",
            "้ำสสน",
        ] {
            assert!(
                !is_code_token(non_code),
                "{non_code:?} should not be a code token"
            );
        }
    }

    #[test]
    fn ide_smart_mode_protects_code_tokens_when_enabled() {
        let eng = engine();
        let mut rules = SmartRulesConfig {
            ide_smart_mode: true,
            ..SmartRulesConfig::default()
        };

        for token in [
            "myVarName",
            "LayoutId",
            "user_id",
            "MAX_LEN",
            "--release",
            "-v",
            "std::mem",
            "foo.bar",
            "println!",
            "0x1A",
        ] {
            assert_eq!(
                eng.evaluate_word(token, LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
                SwitchDecision::Keep,
                "code token {token:?} should be kept when ide_smart_mode is enabled"
            );
        }

        // CapsLock inversion still works with ide_smart_mode enabled
        assert_eq!(
            eng.evaluate_word("hELLO", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("Hello"),
            }
        );

        // When ide_smart_mode is disabled, `-v` (which is "ขอ" in Kedmanee) can convert
        rules.ide_smart_mode = false;
        assert_eq!(
            eng.evaluate_word("-v", LayoutId::EnUs, LayoutId::ThKedmanee, &rules, &[]),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("ขอ"),
            }
        );
    }

    #[test]
    fn switch_sensitivity_controls_mid_word_aggressiveness() {
        let eng = engine();
        let mut cfg = pro_config();

        // Conservative: requires exact target lexicon match with len >= 4
        cfg.smart_rules.sensitivity = SwitchSensitivity::Conservative;
        assert_eq!(
            eng.evaluate_mid_word_with_config("l;y", LayoutId::EnUs, &cfg, None),
            SwitchDecision::Keep
        );
        assert_eq!(
            eng.evaluate_mid_word_with_config("้ำส", LayoutId::ThKedmanee, &cfg, None),
            SwitchDecision::Keep
        );
        assert_eq!(
            eng.evaluate_mid_word_with_config("l;ylfu", LayoutId::EnUs, &cfg, None),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สวัสดี"),
            }
        );
        assert_eq!(
            eng.evaluate_mid_word_with_config("้ำสสน", LayoutId::ThKedmanee, &cfg, None),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("hello"),
            }
        );
        // Normal boundary switching remains unchanged under Conservative
        assert_eq!(
            eng.evaluate_word_with_config("wfh", LayoutId::EnUs, &cfg, None, false),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("ได้"),
            }
        );

        // Aggressive: triggers at >= 2 chars on impossible cluster / strong target prefix margin
        cfg.smart_rules.sensitivity = SwitchSensitivity::Aggressive;
        assert_eq!(
            eng.evaluate_mid_word_with_config("l;", LayoutId::EnUs, &cfg, None),
            SwitchDecision::Convert {
                target_layout: LayoutId::ThKedmanee,
                replacement: String::from("สว"),
            }
        );
        assert_eq!(
            eng.evaluate_mid_word_with_config("้ำ", LayoutId::ThKedmanee, &cfg, None),
            SwitchDecision::Convert {
                target_layout: LayoutId::EnUs,
                replacement: String::from("he"),
            }
        );
        // Normal 2-char prefixes still must not falsely trigger
        assert_eq!(
            eng.evaluate_mid_word_with_config("th", LayoutId::EnUs, &cfg, None),
            SwitchDecision::Keep
        );
        assert_eq!(
            eng.evaluate_mid_word_with_config("สว", LayoutId::ThKedmanee, &cfg, None),
            SwitchDecision::Keep
        );
    }

    #[test]
    fn cycle_text_case_cycles_ascii_and_preserves_thai() {
        assert_eq!(cycle_text_case("hello world"), "HELLO WORLD");
        assert_eq!(cycle_text_case("HELLO WORLD"), "Hello World");
        assert_eq!(cycle_text_case("Hello World"), "hello world");
        assert_eq!(cycle_text_case("hELLO"), "hello");
        assert_eq!(cycle_text_case("สวัสดี hello"), "สวัสดี HELLO");
        assert_eq!(cycle_text_case("สวัสดี HELLO"), "สวัสดี Hello");
        assert_eq!(cycle_text_case("สวัสดี Hello"), "สวัสดี hello");
        assert_eq!(cycle_text_case("สวัสดี"), "สวัสดี");
        assert_eq!(cycle_text_case("123!"), "123!");
    }

    #[test]
    fn normalize_thai_typography_collapses_sara_e_and_deduplicates_marks() {
        assert_eq!(normalize_thai_typography("เเบบ"), "แบบ");
        assert_eq!(normalize_thai_typography("เเเบบ"), "แเบบ");
        assert_eq!(normalize_thai_typography("เเเเ"), "แแ");
        assert_eq!(normalize_thai_typography("กก่่"), "กก่");
        assert_eq!(normalize_thai_typography("กก้้้"), "กก้");
        assert_eq!(normalize_thai_typography("ปิิ"), "ปิ");
        assert_eq!(normalize_thai_typography("กิ่"), "กิ่");
        assert_eq!(normalize_thai_typography("เเบบทดสอบ่่ีี๊๊๋๋์์ััึึืืุุูู"), "แบบทดสอบ่ี๊๋์ัึืุู");
        assert_eq!(normalize_thai_typography("hello world"), "hello world");
        assert_eq!(normalize_thai_typography(""), "");
    }

    #[test]
    fn toggle_thai_digits_converts_both_directions() {
        assert_eq!(toggle_thai_digits("0123456789"), "๐๑๒๓๔๕๖๗๘๙");
        assert_eq!(toggle_thai_digits("๐๑๒๓๔๕๖๗๘๙"), "0123456789");
        assert_eq!(toggle_thai_digits("ปี 2569"), "ปี ๒๕๖๙");
        assert_eq!(toggle_thai_digits("ปี ๒๕๖๙"), "ปี 2569");
        assert_eq!(toggle_thai_digits("ผสม ๒569"), "ผสม 2569");
        assert_eq!(toggle_thai_digits("abc"), "abc");
    }

    #[test]
    fn expand_snippet_variables_replaces_datetime_and_clipboard() {
        let now = chrono::Local::now();
        let expected_date = now.format("%Y-%m-%d").to_string();
        let expected_time = now.format("%H:%M").to_string();
        let expected_datetime = now.format("%Y-%m-%d %H:%M").to_string();

        let expanded = expand_snippet_variables(
            "D={date} T={time} DT={datetime} CB={clipboard}",
            Some("https://example.com"),
        );
        assert_eq!(
            expanded,
            format!(
                "D={expected_date} T={expected_time} DT={expected_datetime} CB=https://example.com"
            )
        );
        assert_eq!(expand_snippet_variables("CB=[{clipboard}]", None), "CB=[]");
        assert_eq!(
            expand_snippet_variables("{clipboard}", Some("{date}")),
            "{date}"
        );
    }

    #[test]
    fn is_sensitive_context_detects_password_managers_and_titles() {
        assert!(is_sensitive_context("1Password.exe", "Vault"));
        assert!(is_sensitive_context("Bitwarden.exe", ""));
        assert!(is_sensitive_context("KeePassXC.exe", "Database"));
        assert!(is_sensitive_context("keepass.exe", "Main"));
        assert!(is_sensitive_context("LastPass.exe", ""));
        assert!(is_sensitive_context("Dashlane.exe", ""));
        assert!(is_sensitive_context("Enpass.exe", ""));
        assert!(is_sensitive_context("consent.exe", "User Account Control"));

        assert!(is_sensitive_context("chrome.exe", "Enter Password - Login"));
        assert!(is_sensitive_context("app.exe", "Unlock Passphrase"));
        assert!(is_sensitive_context("msedge.exe", "New InPrivate window"));
        assert!(is_sensitive_context(
            "chrome.exe",
            "Google Chrome Incognito"
        ));
        assert!(is_sensitive_context("firefox.exe", "Private Browsing"));
        assert!(is_sensitive_context(
            "mstsc.exe",
            "Windows Security - Enter PIN"
        ));

        assert!(!is_sensitive_context("Code.exe", "mod.rs - RightLang"));
        assert!(!is_sensitive_context("notepad.exe", "Untitled - Notepad"));
    }

    #[test]
    fn recommended_app_rules_returns_expected_starter_profiles() {
        let rules = recommended_app_rules();
        assert_eq!(rules.len(), 8);
        assert!(rules.iter().all(|rule| rule.enabled));

        let find_action = |proc_name: &str| {
            rules
                .iter()
                .find(|r| r.process_name == proc_name)
                .map(|r| r.action)
        };

        assert_eq!(
            find_action("Code.exe"),
            Some(AppAction::ForceLayout(LayoutId::EnUs))
        );
        assert_eq!(
            find_action("WindowsTerminal.exe"),
            Some(AppAction::ForceLayout(LayoutId::EnUs))
        );
        assert_eq!(
            find_action("powershell.exe"),
            Some(AppAction::ForceLayout(LayoutId::EnUs))
        );
        assert_eq!(find_action("LINE.exe"), Some(AppAction::AutoSwitch(true)));
        assert_eq!(
            find_action("WINWORD.EXE"),
            Some(AppAction::AutoSwitch(true))
        );
        assert_eq!(find_action("KeePassXC.exe"), Some(AppAction::Exclude));
        assert_eq!(find_action("Bitwarden.exe"), Some(AppAction::Exclude));
        assert_eq!(find_action("1Password.exe"), Some(AppAction::Exclude));
    }
}
