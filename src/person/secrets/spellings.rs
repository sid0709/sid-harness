//! A secret written another way than it was kept (the app's docs/diary-memory-keys.md §6.6): a card's or an account's
//! number shown in groups (`4242 4242 4242 4242`, `4242-4242-…`) or run together, one of letters and digits likewise,
//! and a key shown in another case. A page that formats what was typed into it must not show it to the model that way
//! either.

/// The fewest digits, or letters and digits, a value must have for them to be looked for however they are spaced.
const MIN_DIGITS: usize = 6;
/// The fewest characters a value of letters and digits must have to be looked for in any case.
const MIN_CASED: usize = 8;

/// Whether a character may stand between the digits of a number as a page shows it.
fn separator(c: char) -> bool {
    matches!(c, ' ' | '-' | '.' | '/' | '\u{a0}')
}

/// The byte ranges of `text` where `value` stands written another way than it is, longest first and not
/// overlapping. Empty when the value is neither a number nor a key.
pub(super) fn find(text: &str, value: &str) -> Vec<(usize, usize)> {
    let mut found = spaced(text, value);
    found.extend(cased(text, value));
    found.sort_by_key(|(start, end)| (*start, std::cmp::Reverse(*end)));
    let mut out: Vec<(usize, usize)> = Vec::new();
    for range in found {
        if out.last().is_none_or(|last| range.0 >= last.1) {
            out.push(range);
        }
    }
    out
}

/// The places of a value made of digits and separators, or of letters, digits and separators: its letters, in any
/// case, and its digits in the same order with separators of any kind between them, and nothing of their kind just
/// before or after. Words with no digit are no number, and are left to `cased`.
fn spaced(text: &str, value: &str) -> Vec<(usize, usize)> {
    let wanted: Vec<char> = value.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
    if wanted.len() < MIN_DIGITS || !value.chars().all(|c| c.is_ascii_alphanumeric() || separator(c)) || !wanted.iter().any(char::is_ascii_digit) {
        return Vec::new();
    }
    let lettered = wanted.iter().any(char::is_ascii_alphabetic);
    let kin = |c: char| c.is_ascii_digit() || lettered && c.is_ascii_alphabetic();
    let chars: Vec<(usize, char)> = text.char_indices().map(|(byte, c)| (byte, c.to_ascii_lowercase())).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let starts = chars[at].1 == wanted[0] && (at == 0 || !kin(chars[at - 1].1));
        if starts && let Some(end) = spaced_from(&chars, at, &wanted) {
            let after = chars.get(end).map(|(_, c)| *c);
            if !after.is_some_and(kin) {
                let end_byte = chars.get(end).map_or(text.len(), |(byte, _)| *byte);
                // One of letters and digits in its own spelling is left to the exact match, as in `cased`.
                if !lettered || &text[chars[at].0..end_byte] != value {
                    out.push((chars[at].0, end_byte));
                }
                at = end;
                continue;
            }
        }
        at += 1;
    }
    out
}

/// Where `wanted` ends, read from `at` with at most two separators between two of its characters.
fn spaced_from(chars: &[(usize, char)], at: usize, wanted: &[char]) -> Option<usize> {
    let mut i = at;
    for (n, own) in wanted.iter().enumerate() {
        if n > 0 {
            let mut gap = 0;
            while i < chars.len() && separator(chars[i].1) && gap < 2 {
                i += 1;
                gap += 1;
            }
        }
        if chars.get(i).map(|(_, c)| *c) != Some(*own) {
            return None;
        }
        i += 1;
    }
    Some(i)
}

/// The places of a value of letters and digits written in another case.
fn cased(text: &str, value: &str) -> Vec<(usize, usize)> {
    let letters = value.chars().any(|c| c.is_ascii_alphabetic());
    if !value.is_ascii() || value.len() < MIN_CASED || !letters {
        return Vec::new();
    }
    // Lowered so, a text keeps its length whatever language stands around the key.
    let (low_text, low_value) = (text.to_ascii_lowercase(), value.to_ascii_lowercase());
    low_text.match_indices(&low_value).map(|(at, _)| (at, at + value.len())).filter(|(at, end)| &text[*at..*end] != value).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str, value: &str) -> String {
        let mut out = text.to_string();
        for (start, end) in find(text, value).into_iter().rev() {
            out.replace_range(start..end, "#");
        }
        out
    }

    #[test]
    fn a_number_is_found_however_the_page_spaces_it_and_never_inside_a_longer_one() {
        let card = "4242424242424242";
        assert_eq!(marked("Card 4242 4242 4242 4242 kept", card), "Card # kept");
        assert_eq!(marked("4242-4242-4242-4242.", card), "#.");
        assert_eq!(marked("Order 94242424242424242", card), "Order 94242424242424242", "inside a longer number");
        assert_eq!(marked("ID 900101-1234567", "9001011234567"), "ID #");
        assert_eq!(marked("Pin 4711", "4711"), "Pin 4711", "too few digits to look for");
        assert!(find("4242 4242", "Jane Doe").is_empty());
    }

    #[test]
    fn a_key_is_found_in_another_case_and_its_own_spelling_is_left_to_the_exact_match() {
        assert_eq!(marked("token SK-LIVE-ABC12345", "sk-live-abc12345"), "token #");
        assert!(find("sk-live-abc12345", "sk-live-abc12345").is_empty());
        assert!(find("ABCDEFG", "abcdefg").is_empty(), "too short to look for");
        assert_eq!(marked("パスワードは QUIET#HARBOUR です", "quiet#harbour"), "パスワードは # です");
    }

    #[test]
    fn a_number_of_letters_and_digits_is_found_however_it_is_set_apart() {
        for written in ["KT40118", "kt-40-118", "Kt 40 118", "KT.40 - 118"] {
            let found = if written.contains(" - ") { format!("No. {written} stays") } else { "No. # stays".to_string() };
            assert_eq!(marked(&format!("No. {written} stays"), "KT 40-118"), found, "at most two separators in a row");
        }
        assert_eq!(marked("AKT 40-1189 and KT 40-1180", "KT 40-118"), "AKT 40-1189 and KT 40-1180", "inside another number");
        assert_eq!(marked("番号 kt40118番", "KT 40-118"), "番号 #番");
        assert_eq!(marked("QUIET HARBOUR 7", "Quiet-Harbour-7"), "#");
        assert_eq!(marked("quiet and harbour", "quiet harbour"), "quiet and harbour");
        assert_eq!(marked("Order 4 200 11", "order-42"), "Order 4 200 11");
        assert_eq!(marked("Flat A 12", "A12"), "Flat A 12", "too short to look for");
    }
}
