//! Bidirectional keyboard layout mapping tables for English QWERTY, Thai Kedmanee, Thai Pattachote, and Thai Manoonchai.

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

/// `(english_qwerty, thai_manoonchai)` pairs covering all 47 standard US keys (unshifted + shifted).
const MANOONCHAI_MAP: &[(char, char)] = &[
    // Row 1: Number row (unshifted - Arabic digits preserved)
    ('`', '`'),
    ('1', '1'),
    ('2', '2'),
    ('3', '3'),
    ('4', '4'),
    ('5', '5'),
    ('6', '6'),
    ('7', '7'),
    ('8', '8'),
    ('9', '9'),
    ('0', '0'),
    ('-', '-'),
    ('=', '='),
    // Row 1: Number row (shifted - standard symbols preserved)
    ('~', '~'),
    ('!', '!'),
    ('@', '@'),
    ('#', '#'),
    ('$', '$'),
    ('%', '%'),
    ('^', '^'),
    ('&', '&'),
    ('*', '*'),
    ('(', '('),
    (')', ')'),
    ('_', '_'),
    ('+', '+'),
    // Row 2: QWERTY row (unshifted)
    ('q', 'ใ'),
    ('w', 'ต'),
    ('e', 'ห'),
    ('r', 'ล'),
    ('t', 'ส'),
    ('y', 'ป'),
    ('u', 'ั'),
    ('i', 'ก'),
    ('o', 'ิ'),
    ('p', 'บ'),
    ('[', '็'),
    (']', 'ฬ'),
    ('\\', 'ฯ'),
    // Row 2: QWERTY row (shifted)
    ('Q', 'ฒ'),
    ('W', 'ฏ'),
    ('E', 'ซ'),
    ('R', 'ญ'),
    ('T', 'ฟ'),
    ('Y', 'ฉ'),
    ('U', 'ึ'),
    ('I', 'ธ'),
    ('O', 'ฐ'),
    ('P', 'ฎ'),
    ('{', 'ฆ'),
    ('}', 'ฑ'),
    ('|', 'ฌ'),
    // Row 3: ASDF row (unshifted)
    ('a', 'ง'),
    ('s', 'เ'),
    ('d', 'ร'),
    ('f', 'น'),
    ('g', 'ม'),
    ('h', 'อ'),
    ('j', 'า'),
    ('k', '่'),
    ('l', '้'),
    (';', 'ว'),
    ('\'', 'ื'),
    // Row 3: ASDF row (shifted)
    ('A', 'ษ'),
    ('S', 'ถ'),
    ('D', 'แ'),
    ('F', 'ช'),
    ('G', 'พ'),
    ('H', 'ผ'),
    ('J', 'ำ'),
    ('K', 'ข'),
    ('L', 'โ'),
    (':', 'ภ'),
    ('"', '"'),
    // Row 4: ZXCV row (unshifted)
    ('z', 'ุ'),
    ('x', 'ไ'),
    ('c', 'ท'),
    ('v', 'ย'),
    ('b', 'จ'),
    ('n', 'ค'),
    ('m', 'ี'),
    (',', 'ด'),
    ('.', 'ะ'),
    ('/', 'ู'),
    // Row 4: ZXCV row (shifted)
    ('Z', 'ฤ'),
    ('X', 'ฝ'),
    ('C', 'ๆ'),
    ('V', 'ณ'),
    ('B', '๊'),
    ('N', '๋'),
    ('M', '์'),
    ('<', 'ศ'),
    ('>', 'ฮ'),
    ('?', '?'),
];

const fn table_for(layout: LayoutId) -> Option<&'static [(char, char)]> {
    match layout {
        LayoutId::EnUs => None,
        LayoutId::ThKedmanee => Some(KEDMANEE_MAP),
        LayoutId::ThPattachote => Some(PATTACHOTE_MAP),
        LayoutId::ThManoonchai => Some(MANOONCHAI_MAP),
    }
}

/// Converts a single character from `from` layout to `to` layout, returning `ch` if unmapped.
#[must_use]
pub fn convert_char(ch: char, from: LayoutId, to: LayoutId) -> char {
    if from == to {
        return ch;
    }

    match (table_for(from), table_for(to)) {
        (None, Some(to_table)) => lookup_forward(to_table, ch),
        (Some(from_table), None) => lookup_reverse(from_table, ch),
        (Some(from_table), Some(to_table)) => {
            let en = lookup_reverse(from_table, ch);
            if en == ch && !is_ascii_key_in_map(from_table, ch) {
                ch
            } else {
                lookup_forward(to_table, en)
            }
        }
        (None, None) => ch,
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

    #[test]
    fn manoonchai_map_is_complete_and_bijective() {
        assert_eq!(MANOONCHAI_MAP.len(), 94);
        let en_set: HashSet<char> = MANOONCHAI_MAP.iter().map(|&(e, _)| e).collect();
        let th_set: HashSet<char> = MANOONCHAI_MAP.iter().map(|&(_, t)| t).collect();
        assert_eq!(en_set.len(), 94, "duplicate English key in Manoonchai");
        assert_eq!(th_set.len(), 94, "duplicate Thai char in Manoonchai");
    }
}
