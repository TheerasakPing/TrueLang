//! Bidirectional keyboard layout mapping tables for English QWERTY, Thai Kedmanee, and Thai Pattachote.

use crate::models::LayoutId;

/// `(english_qwerty, thai_kedmanee)` pairs covering all 47 standard US keys (unshifted + shifted).
const KEDMANEE_MAP: &[(char, char)] = &[
    // Row 1: Number row (unshifted)
    ('`', '_'),
    ('1', 'ๅ'),
    ('2', '/'),
    ('3', '-'),
    ('4', 'ภ'),
    ('5', 'ถ'),
    ('6', 'ุ'),
    ('7', 'ึ'),
    ('8', 'ค'),
    ('9', 'ต'),
    ('0', 'จ'),
    ('-', 'ข'),
    ('=', 'ช'),
    // Row 1: Number row (shifted)
    ('~', '%'),
    ('!', '+'),
    ('@', '๑'),
    ('#', '๒'),
    ('$', '๓'),
    ('%', '๔'),
    ('^', 'ู'),
    ('&', '฿'),
    ('*', '๕'),
    ('(', '๖'),
    (')', '๗'),
    ('_', '๘'),
    ('+', '๙'),
    // Row 2: QWERTY row (unshifted)
    ('q', 'ๆ'),
    ('w', 'ไ'),
    ('e', 'ำ'),
    ('r', 'พ'),
    ('t', 'ะ'),
    ('y', 'ั'),
    ('u', 'ี'),
    ('i', 'ร'),
    ('o', 'น'),
    ('p', 'ย'),
    ('[', 'บ'),
    (']', 'ล'),
    ('\\', 'ฃ'),
    // Row 2: QWERTY row (shifted)
    ('Q', '๐'),
    ('W', '"'),
    ('E', 'ฎ'),
    ('R', 'ฑ'),
    ('T', 'ธ'),
    ('Y', 'ํ'),
    ('U', '๊'),
    ('I', 'ณ'),
    ('O', 'ฯ'),
    ('P', 'ญ'),
    ('{', 'ฐ'),
    ('}', ','),
    ('|', 'ฅ'),
    // Row 3: ASDF row (unshifted)
    ('a', 'ฟ'),
    ('s', 'ห'),
    ('d', 'ก'),
    ('f', 'ด'),
    ('g', 'เ'),
    ('h', '้'),
    ('j', '่'),
    ('k', 'า'),
    ('l', 'ส'),
    (';', 'ว'),
    ('\'', 'ง'),
    // Row 3: ASDF row (shifted)
    ('A', 'ฤ'),
    ('S', 'ฆ'),
    ('D', 'ฏ'),
    ('F', 'โ'),
    ('G', 'ฌ'),
    ('H', '็'),
    ('J', '๋'),
    ('K', 'ษ'),
    ('L', 'ศ'),
    (':', 'ซ'),
    ('"', '.'),
    // Row 4: ZXCV row (unshifted)
    ('z', 'ผ'),
    ('x', 'ป'),
    ('c', 'แ'),
    ('v', 'อ'),
    ('b', 'ิ'),
    ('n', 'ื'),
    ('m', 'ท'),
    (',', 'ม'),
    ('.', 'ใ'),
    ('/', 'ฝ'),
    // Row 4: ZXCV row (shifted)
    ('Z', '('),
    ('X', ')'),
    ('C', 'ฉ'),
    ('V', 'ฮ'),
    ('B', 'ฺ'),
    ('N', '์'),
    ('M', '?'),
    ('<', 'ฒ'),
    ('>', 'ฬ'),
    ('?', 'ฦ'),
];

/// `(english_qwerty, thai_pattachote)` pairs covering all 47 standard US keys (unshifted + shifted).
const PATTACHOTE_MAP: &[(char, char)] = &[
    // Row 1: Number row (unshifted)
    ('`', '฿'),
    ('1', '='),
    ('2', '๒'),
    ('3', '๓'),
    ('4', '๔'),
    ('5', '๕'),
    ('6', 'ู'),
    ('7', '๗'),
    ('8', '๘'),
    ('9', '๙'),
    ('0', '๐'),
    ('-', '๑'),
    ('=', '๖'),
    // Row 1: Number row (shifted)
    ('~', '๏'),
    ('!', '+'),
    ('@', '"'),
    ('#', '/'),
    ('$', ','),
    ('%', '?'),
    ('^', 'ุ'),
    ('&', '_'),
    ('*', '('),
    ('(', ')'),
    (')', '-'),
    ('_', '%'),
    ('+', 'ฯ'),
    // Row 2: QWERTY row (unshifted)
    ('q', '็'),
    ('w', 'ต'),
    ('e', 'ย'),
    ('r', 'อ'),
    ('t', 'ร'),
    ('y', '่'),
    ('u', 'ด'),
    ('i', 'ม'),
    ('o', 'ว'),
    ('p', 'แ'),
    ('[', 'ใ'),
    (']', 'ฌ'),
    ('\\', 'ฅ'),
    // Row 2: QWERTY row (shifted)
    ('Q', '๊'),
    ('W', 'ฤ'),
    ('E', 'ๆ'),
    ('R', 'ญ'),
    ('T', 'ษ'),
    ('Y', 'ึ'),
    ('U', 'ฝ'),
    ('I', 'ซ'),
    ('O', 'ถ'),
    ('P', 'ฒ'),
    ('{', 'ฎ'),
    ('}', 'ฏ'),
    ('|', 'ฃ'),
    // Row 3: ASDF row (unshifted)
    ('a', '้'),
    ('s', 'ท'),
    ('d', 'ง'),
    ('f', 'ก'),
    ('g', 'ั'),
    ('h', 'ี'),
    ('j', 'า'),
    ('k', 'น'),
    ('l', 'เ'),
    (';', 'ไ'),
    ('\'', 'ข'),
    // Row 3: ASDF row (shifted)
    ('A', '๋'),
    ('S', 'ธ'),
    ('D', 'ำ'),
    ('F', 'ณ'),
    ('G', '์'),
    ('H', 'ื'),
    ('J', 'ผ'),
    ('K', 'ช'),
    ('L', 'โ'),
    (':', 'ฮ'),
    ('"', 'ฆ'),
    // Row 4: ZXCV row (unshifted)
    ('z', 'บ'),
    ('x', 'ป'),
    ('c', 'ล'),
    ('v', 'ห'),
    ('b', 'ิ'),
    ('n', 'ค'),
    ('m', 'ส'),
    (',', 'ะ'),
    ('.', 'จ'),
    ('/', 'พ'),
    // Row 4: ZXCV row (shifted)
    ('Z', 'ฐ'),
    ('X', 'ฬ'),
    ('C', 'ภ'),
    ('V', 'ฑ'),
    ('B', 'ฺ'),
    ('N', 'ศ'),
    ('M', 'ฉ'),
    ('<', 'ฟ'),
    ('>', 'ๅ'),
    ('?', 'ฦ'),
];

/// Converts a single character from `from` layout to `to` layout, returning `ch` if unmapped.
#[must_use]
pub fn convert_char(ch: char, from: LayoutId, to: LayoutId) -> char {
    if from == to {
        return ch;
    }

    match (from, to) {
        (LayoutId::EnUs, LayoutId::ThKedmanee) => lookup_forward(KEDMANEE_MAP, ch),
        (LayoutId::ThKedmanee, LayoutId::EnUs) => lookup_reverse(KEDMANEE_MAP, ch),
        (LayoutId::EnUs, LayoutId::ThPattachote) => lookup_forward(PATTACHOTE_MAP, ch),
        (LayoutId::ThPattachote, LayoutId::EnUs) => lookup_reverse(PATTACHOTE_MAP, ch),
        (LayoutId::ThKedmanee, LayoutId::ThPattachote) => {
            let en = lookup_reverse(KEDMANEE_MAP, ch);
            if en == ch && !is_ascii_key_in_map(KEDMANEE_MAP, ch) {
                ch
            } else {
                lookup_forward(PATTACHOTE_MAP, en)
            }
        }
        (LayoutId::ThPattachote, LayoutId::ThKedmanee) => {
            let en = lookup_reverse(PATTACHOTE_MAP, ch);
            if en == ch && !is_ascii_key_in_map(PATTACHOTE_MAP, ch) {
                ch
            } else {
                lookup_forward(KEDMANEE_MAP, en)
            }
        }
        _ => ch,
    }
}

/// Converts `input` character-by-character from `from` layout to `to` layout.
#[must_use]
pub fn convert_text(input: &str, from: LayoutId, to: LayoutId) -> String {
    if from == to || input.is_empty() {
        return input.to_owned();
    }

    input.chars().map(|ch| convert_char(ch, from, to)).collect()
}

fn lookup_forward(table: &[(char, char)], ch: char) -> char {
    for &(src, dst) in table {
        if src == ch {
            return dst;
        }
    }
    ch
}

fn lookup_reverse(table: &[(char, char)], ch: char) -> char {
    for &(src, dst) in table {
        if dst == ch {
            return src;
        }
    }
    ch
}

fn is_ascii_key_in_map(table: &[(char, char)], ch: char) -> bool {
    table.iter().any(|&(src, _)| src == ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn kedmanee_map_is_complete_and_bijective() {
        assert_eq!(KEDMANEE_MAP.len(), 94);
        let en_set: HashSet<char> = KEDMANEE_MAP.iter().map(|&(e, _)| e).collect();
        let th_set: HashSet<char> = KEDMANEE_MAP.iter().map(|&(_, t)| t).collect();
        assert_eq!(en_set.len(), 94, "duplicate English key in Kedmanee");
        assert_eq!(th_set.len(), 94, "duplicate Thai char in Kedmanee");
    }

    #[test]
    fn pattachote_map_is_complete_and_bijective() {
        assert_eq!(PATTACHOTE_MAP.len(), 94);
        let en_set: HashSet<char> = PATTACHOTE_MAP.iter().map(|&(e, _)| e).collect();
        let th_set: HashSet<char> = PATTACHOTE_MAP.iter().map(|&(_, t)| t).collect();
        assert_eq!(en_set.len(), 94, "duplicate English key in Pattachote");
        assert_eq!(th_set.len(), 94, "duplicate Thai char in Pattachote");
    }
}
