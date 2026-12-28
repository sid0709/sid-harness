//! A value on its way into a cell and back: what Sheets would take for something else is written as text, and what a cell shows is
//! known again though the cell's format gives it another look.

use super::read::typed_number;

/// The value as it is pasted. Sheets reads a pasted text as if it were typed: a code loses its zeros in front, a phone number with
/// a plus is a formula that fails, a long number its last digits. An apostrophe in front keeps such a text as it is, and is not shown.
pub(super) fn pasted(value: &str) -> String {
    let plain = value.trim();
    let digits = plain.chars().all(|c| c.is_ascii_digit());
    let number = typed_number(plain).is_some();
    let taken_apart = plain.starts_with(['+', '\'', '='])
        || (plain.starts_with('-') && plain.len() > 1 && !number)
        || (digits && plain.len() > 1 && plain.starts_with('0'))
        || (digits && plain.len() > 15)
        || scientific(plain);
    if taken_apart { format!("'{value}") } else { value.to_string() }
}

/// A code such as `12E5`, which reads as a number.
fn scientific(text: &str) -> bool {
    let Some((front, back)) = text.split_once(['e', 'E']) else { return false };
    let digits = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    digits(&front.replacen('.', "", 1)) && digits(back.trim_start_matches(['+', '-']))
}

/// Whether what a cell shows is the value that was written: the text itself, the number in the cell's format (`5` as `$5.00`, `0.25` as
/// `25%`), or the day in another order. A code that lost its zeros is not the same.
pub(super) fn same(shown: &str, wanted: &str) -> bool {
    if shown == wanted {
        return true;
    }
    if shown.is_empty() || wanted.is_empty() {
        return false;
    }
    if let Some((number, _)) = typed_number(wanted).or_else(|| money(wanted)) {
        return money(shown).is_some_and(|(shows, decimals)| (shows - number).abs() <= 0.5 * 10f64.powi(-decimals) + 1e-9);
    }
    day(wanted).is_some_and(|wanted| {
        let mut left = parts(shown);
        let mut has = |number: i32| left.iter().position(|part| *part == number).map(|at| left.remove(at)).is_some();
        (has(wanted.0) || has(wanted.0 % 100)) && has(wanted.1) && has(wanted.2)
    })
}

/// A number with what a format puts around it (`$1,200.50`, `1.200,50 €`, `(5)`, `25%`), and how many decimals it shows; for a
/// percentage, those of the number it stands for. A code, a day or a phone number is none.
fn money(text: &str) -> Option<(f64, i32)> {
    const MARKS: [&str; 19] = ["", "$", "€", "£", "¥", "₩", "₹", "₽", "₺", "₫", "฿", "R$", "USD", "EUR", "KRW", "GBP", "JPY", "CHF", "kr"];
    let mark: String = text.chars().filter(|c| !(c.is_ascii_digit() || c.is_whitespace() || matches!(c, '.' | ',' | '-' | '(' | ')' | '%'))).collect();
    let bare: String = text.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-')).collect();
    let (less, bare) = bare.strip_prefix('-').map_or((text.trim().starts_with('('), bare.as_str()), |rest| (true, rest));
    if !MARKS.contains(&mark.as_str()) || bare.contains('-') || !bare.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // The last mark is the decimal one, unless it stands before three digits as those between thousands do.
    let decimals = bare.rfind(['.', ',']).map(|at| bare.len() - at - 1).filter(|decimals| *decimals != 3 || bare.starts_with("0.") || bare.starts_with("0,")).unwrap_or(0);
    let digits: String = bare.chars().filter(char::is_ascii_digit).collect();
    if digits.starts_with('0') && digits.len() - decimals > 1 {
        return None;
    }
    let decimals = i32::try_from(decimals).ok()?;
    let number = digits.parse::<f64>().ok()? / 10f64.powi(decimals) * if less { -1.0 } else { 1.0 };
    Some(if text.trim().ends_with('%') { (number / 100.0, decimals + 2) } else { (number, decimals) })
}

/// A day written with its year first, as `(year, month, day)`.
fn day(text: &str) -> Option<(i32, i32, i32)> {
    let numbers: Vec<i32> = text.split('-').map(str::parse).collect::<Result<_, _>>().ok()?;
    match numbers[..] {
        [year @ 1000..=9999, month @ 1..=12, day @ 1..=31] => Some((year, month, day)),
        _ => None,
    }
}

/// The numbers of a day as a cell shows it, a month's name as its number.
fn parts(shown: &str) -> Vec<i32> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    shown
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|part| {
            let word = part.to_lowercase();
            part.parse().ok().or_else(|| MONTHS.iter().position(|month| word.starts_with(month)).and_then(|at| i32::try_from(at + 1).ok()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Sheets took them on 2026-12-28: `007` became 7, and a phone number `#ERROR!`.
    #[test]
    fn what_sheets_would_take_for_something_else_is_written_as_text() {
        for code in ["007", "02139", "+1 312 555 0100", "12345678901234567890", "12E5", "- a dash first", "'quoted'"] {
            assert_eq!(pasted(code), format!("'{code}"));
        }
        for plain in ["1200", "0", "0.5", "-5", "-1.5", "$4.50", "2026-12-28", "Rent", "-", "", "1-2", "East 5"] {
            assert_eq!(pasted(plain), plain);
        }
    }

    #[test]
    fn a_value_is_known_again_in_the_cells_format_and_a_changed_one_is_not() {
        for (shown, wanted) in [("$5.00", "5"), ("1,200", "1200"), ("$1,200.50", "1200.5"), ("1.200,50 €", "1200.5"), ("25%", "0.25"), ("25.00%", "0.25"), ("(5.00)", "-5"), ("-$5.00", "-5"), ("4.57", "4.567"), ("$4.50", "$4.5"), ("12/28/2026", "2026-12-28"), ("28.12.26", "2026-12-28"), ("Dec 28, 2026", "2026-12-28"), ("0.125", "0.125")] {
            assert!(same(shown, wanted), "{shown} is {wanted}");
        }
        for (shown, wanted) in [("7", "007"), ("$5.00", "6"), ("", "5"), ("5", ""), ("Rent", "Food"), ("12/27/2026", "2026-12-28"), ("#ERROR!", "+1 312"), ("50%", "50"), ("1,200", "1.2"), ("B5", "A5"), ("2139", "02139"), ("$2,139.00", "02139"), ("312-555-0101", "312-555-0100"), ("5 rooms", "5")] {
            assert!(!same(shown, wanted), "{shown} is not {wanted}");
        }
    }
}
