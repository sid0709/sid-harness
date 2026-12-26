//! The words of a file as they are kept: which way its letters are written, read from the bytes themselves.

use encoding_rs::{EUC_JP, EUC_KR, Encoding, GB18030, SHIFT_JIS, UTF_16BE, UTF_16LE, WINDOWS_1252};

/// The ways of writing letters tried when a file is not UTF-8 and does not say which it is. Each reads bytes of the others
/// without a complaint now and then, so the one whose words look most like words of its language is taken.
const OTHER_WAYS: &[&Encoding] = &[EUC_KR, SHIFT_JIS, EUC_JP, GB18030, WINDOWS_1252];
/// How much of a file is read to tell how its letters are written.
const JUDGED: usize = 64 * 1024;

/// Whether bytes from the start of a file are words, in any of the ways letters are written.
pub(crate) fn is_words(head: &[u8]) -> bool {
    if marked(head).is_some() || utf16(head).is_some() {
        return true;
    }
    if head.contains(&0) {
        return false;
    }
    // Signs that control a machine and no text has: a line's end, a tab, a form feed and an escape aside.
    let controls = head.iter().filter(|byte| **byte < 0x20 && !matches!(byte, b'\n' | b'\r' | b'\t' | 0x0C | 0x1B)).count();
    if controls * 100 > head.len() {
        return false;
    }
    // A letter that could not be read, or a sign no person writes: bytes of a machine give many of them.
    let broken = |text: &str| text.chars().filter(|sign| matches!(sign, '\u{FFFD}' | '\u{80}'..='\u{9F}' | '\u{E000}'..='\u{F8FF}')).count();
    is_utf8(head) || broken(&decode(head)) * 50 <= head.len()
}

/// The words of a whole file.
pub(crate) fn decode(bytes: &[u8]) -> String {
    if let Some(way) = marked(bytes).or_else(|| utf16(bytes)) {
        return way.decode(bytes).0.into_owned();
    }
    if is_utf8(bytes) {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let judged = &bytes[..bytes.len().min(JUDGED)];
    let best = OTHER_WAYS.iter().min_by_key(|way| unlike(way, judged)).copied().unwrap_or(WINDOWS_1252);
    best.decode_without_bom_handling(bytes).0.into_owned()
}

/// The way a file says its letters are written, by the mark at its start.
fn marked(bytes: &[u8]) -> Option<&'static Encoding> {
    Encoding::for_bom(bytes).map(|(way, _)| way)
}

/// UTF-16 without its mark: plain letters come with an empty byte beside each.
fn utf16(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(1024) & !1];
    if head.len() < 8 {
        return None;
    }
    let empty = |at: usize| head.iter().skip(at).step_by(2).filter(|byte| **byte == 0).count() * 10 >= head.len() / 2 * 8;
    let full = |at: usize| head.iter().skip(at).step_by(2).all(|byte| *byte != 0);
    if empty(1) && full(0) {
        Some(UTF_16LE)
    } else if empty(0) && full(1) {
        Some(UTF_16BE)
    } else {
        None
    }
}

/// Whether bytes are UTF-8, a letter cut off by the end of what was read aside.
fn is_utf8(bytes: &[u8]) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(error) => error.error_len().is_none() && bytes.len() - error.valid_up_to() < 4,
    }
}

/// How little the words that `way` reads look like words of the languages written in it. Bytes of one language read as
/// another's give letters too, only seldom ones: Chinese signs among the Korean, Japanese letters among the Chinese.
fn unlike(way: &'static Encoding, bytes: &[u8]) -> usize {
    let text = way.decode_without_bom_handling(bytes).0;
    let count = |of: fn(char) -> bool| text.chars().filter(|sign| of(*sign)).count();
    let chinese = || count(|sign| ('\u{4E00}'..='\u{9FFF}').contains(&sign));
    let kana = || count(|sign| ('\u{3040}'..='\u{30FF}').contains(&sign));
    let language = if way == EUC_KR {
        chinese() + 2 * seldom(bytes)
    } else if way == GB18030 {
        2 * kana() + seldom(bytes)
    } else if (way == SHIFT_JIS || way == EUC_JP) && kana() == 0 {
        chinese()
    } else {
        0
    };
    odd(&text) + language
}

/// How many letters stand outside the table each of these languages began with, where the seldom ones were added.
fn seldom(bytes: &[u8]) -> usize {
    let (mut at, mut found) = (0, 0);
    while at < bytes.len() {
        if bytes[at] < 0x81 {
            at += 1;
            continue;
        }
        found += usize::from(bytes[at] < 0xA1 || bytes.get(at + 1).is_some_and(|second| *second < 0xA1));
        at += 2;
    }
    found
}

/// How many signs of these words are not ones a person writes: what a wrong reading leaves.
fn odd(text: &str) -> usize {
    text.chars()
        .map(|sign| match sign {
            '\u{FFFD}' => 8,
            // Letters of the languages read here, and the signs between them.
            '\u{AC00}'..='\u{D7A3}' | '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}' | '\u{3000}'..='\u{303F}' | '\u{FF01}'..='\u{FF5E}' => 0,
            '\u{80}'..='\u{9F}' => 6,
            // Half-width Japanese letters and rare signs are what a wrong reading makes of Korean and Chinese.
            '\u{FF61}'..='\u{FF9F}' | '\u{E000}'..='\u{F8FF}' | '\u{3400}'..='\u{4DBF}' => 3,
            'À'..='ÿ' | '–'..='…' | '€' | '™' | '£' | '©' | '®' | '°' => 1,
            sign if sign.is_ascii() => 0,
            _ => 2,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(way: &'static Encoding, text: &str) -> Vec<u8> {
        way.encode(text).0.into_owned()
    }

    #[test]
    fn letters_are_read_in_the_way_they_were_written() {
        // What each of these ways writes can only be tried with letters of its own.
        let korean = "\u{C774}\u{B984},\u{C804}\u{D654}\u{BC88}\u{D638},\u{C8FC}\u{C18C}\n\u{D64D}\u{AE38}\u{B3D9},010-0000-0000,\u{C11C}\u{C6B8}\u{D2B9}\u{BCC4}\u{C2DC} \u{C911}\u{AD6C} \u{C138}\u{C885}\u{B300}\u{B85C} 1\n";
        assert_eq!(decode(&written(EUC_KR, korean)), korean);
        let japanese = "名前,住所\n山田太郎,東京都千代田区一丁目\nこれはテストの文章です。\n";
        assert_eq!(decode(&written(SHIFT_JIS, japanese)), japanese);
        assert_eq!(decode(&written(EUC_JP, japanese)), japanese);
        let chinese = "姓名,地址\n张伟,北京市朝阳区建国路一号\n请在周五之前确认订单。\n";
        assert_eq!(decode(&written(GB18030, chinese)), chinese);
        let french = "Café crème — déjà vu, prix 3 €, voilà l’été.\n";
        assert_eq!(decode(&written(WINDOWS_1252, french)), french);
        assert_eq!(decode(korean.as_bytes()), korean);
        for text in [&written(EUC_KR, korean), &written(SHIFT_JIS, japanese), &written(GB18030, chinese), &written(WINDOWS_1252, french)] {
            assert!(is_words(text));
        }
    }

    #[test]
    fn utf_16_is_read_with_its_mark_and_without() {
        let text = "Name\tCity\r\nAda\tLondon\r\n";
        let little: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(decode(&little), text);
        assert_eq!(decode(&big), text);
        assert_eq!(decode(&[&[0xFF, 0xFE], little.as_slice()].concat()), text);
        assert!(is_words(&little) && is_words(&big));
        assert_eq!(decode(b"\xEF\xBB\xBFabc"), "abc", "the mark is no letter");
    }

    #[test]
    fn a_letter_cut_off_by_the_end_of_what_was_read_is_still_utf_8_and_bytes_of_a_machine_are_no_words() {
        let letters = "あいうえおかき".as_bytes();
        assert!(is_words(&letters[..letters.len() - 1]));
        assert!(!is_words(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 200, 201]));
        assert!(!is_words(b"abc\0\0\0def\x01\x02"));
        assert!(!is_words(format!("{}\0", "many plain words before one empty byte are no text ".repeat(9)).as_bytes()));
        assert!(!is_words(&[0x81, 0xFF, 0x8D, 0xFE, 0x90].repeat(40)), "none of the ways reads these as letters");
        assert!(is_words(b""));
    }
}
