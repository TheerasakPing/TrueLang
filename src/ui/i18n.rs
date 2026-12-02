//! Lightweight UI localization helpers (`En` / `Th`).

use crate::models::UiLanguage;

/// Selects the localized static string for the active [`UiLanguage`].
#[must_use]
pub const fn t(lang: UiLanguage, en: &'static str, th: &'static str) -> &'static str {
    match lang {
        UiLanguage::En => en,
        UiLanguage::Th => th,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_selects_expected_language_string() {
        assert_eq!(t(UiLanguage::En, "Overview", "ภาพรวม"), "Overview");
        assert_eq!(t(UiLanguage::Th, "Overview", "ภาพรวม"), "ภาพรวม");
    }
}
