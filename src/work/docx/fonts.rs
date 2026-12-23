//! The fonts of a document: one name for each run of words, where a page gives a list to choose from, and how wide words are in
//! it, near enough to share a row among its columns. There is no font here to measure them with.

use crate::work::page::{
    css::split,
    look::{Caps, Letters},
};

/// The names a browser gives to what the system draws its own windows with. No document knows them.
const OWN: &[&str] = &["-apple-system", "blinkmacsystemfont", "system-ui", "ui-sans-serif", "ui-serif", "ui-monospace", "ui-rounded", "inherit", "initial", "unset", "math", "emoji", "fangsong"];

/// The font of a list of names, and the next one: what is taken where the first is not there.
pub(super) fn chosen(faces: &str) -> (String, Option<String>) {
    let mut names = split(faces, ',').into_iter().map(|name| name.trim_matches(|sign| sign == '"' || sign == '\'').trim()).filter(|name| !name.is_empty()).filter_map(|name| {
        let low = name.to_ascii_lowercase();
        match low.as_str() {
            "sans-serif" => Some("Arial".to_owned()),
            "serif" => Some("Times New Roman".to_owned()),
            "monospace" => Some("Courier New".to_owned()),
            "cursive" | "fantasy" => Some("Comic Sans MS".to_owned()),
            low if OWN.contains(&low) => None,
            // What another font takes the place of has no name of its own to be written.
            low if low.contains('(') => None,
            _ => Some(name.to_owned()),
        }
    });
    let first = names.next().unwrap_or_else(|| "Arial".into());
    let second = names.find(|name| !name.eq_ignore_ascii_case(&first));
    (first, second)
}

/// The font of the list that has the letters of East Asia, by what such fonts are called.
pub(super) fn eastern(faces: &str) -> Option<String> {
    const SAID: &[&str] = &[
        "gothic", "myeongjo", "myungjo", "mincho", "batang", "gulim", "dotum", "malgun", "nanum", "pretendard", "hiragino", "yahei", "simsun", "simhei", "songti", "heiti", "pingfang", "jhenghei", "mingliu",
        "cjk", "meiryo", "kaiti", "fangsong",
    ];
    // An English font of that name is a gothic of the West.
    const WESTERN: &[&str] = &["century gothic", "franklin gothic", "letter gothic", "news gothic", "trade gothic", "highway gothic"];
    split(faces, ',').into_iter().map(|name| name.trim_matches(|sign| sign == '"' || sign == '\'').trim()).find_map(|name| {
        let low = name.to_lowercase();
        let ends = [" kr", " jp", " sc", " tc", " hk", " k"].iter().any(|end| low.ends_with(end));
        let named = SAID.iter().any(|said| low.contains(said)) && !WESTERN.iter().any(|other| low.starts_with(other));
        (ends || named || name.chars().any(|sign| sign > '\u{2E7F}')).then(|| name.to_owned())
    })
}

/// How wide the signs of ASCII are, from the space on, in thousandths of the letters' size.
const ARIAL: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778,
    722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const TIMES: [u16; 95] = [
    250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278, 500, 500, 500, 500, 500, 500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444, 921, 722, 667, 667, 722, 611, 556, 722,
    722, 333, 389, 722, 611, 889, 722, 722, 556, 722, 667, 556, 611, 722, 722, 944, 722, 722, 611, 333, 278, 333, 469, 500, 333, 444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500, 278, 778, 500, 500,
    500, 500, 333, 389, 278, 500, 500, 722, 500, 500, 444, 480, 200, 480, 541,
];
/// Fonts that pages name, by how their names begin: which of the two each is like, how wide it is beside that one, and how much
/// wider its bold letters are than its others. All of them are measured.
const LIKE: &[(&str, &[u16; 95], f32, f32)] = &[
    ("arial narrow", &ARIAL, 0.82, 1.07),
    ("arial", &ARIAL, 1., 1.07),
    ("helvetica", &ARIAL, 1.01, 1.07),
    ("verdana", &ARIAL, 1.17, 1.12),
    ("tahoma", &ARIAL, 1.02, 1.14),
    ("trebuchet", &ARIAL, 1.04, 1.05),
    ("avenir", &ARIAL, 1.03, 1.08),
    ("gill sans", &ARIAL, 0.93, 1.26),
    ("futura", &ARIAL, 1.04, 1.18),
    ("optima", &ARIAL, 0.98, 1.03),
    ("lato", &ARIAL, 1.01, 1.02),
    ("comic sans", &ARIAL, 1.09, 1.07),
    ("times", &TIMES, 1., 1.07),
    ("georgia", &TIMES, 1.125, 1.16),
    ("palatino", &TIMES, 1.1, 1.02),
    ("baskerville", &TIMES, 1.01, 1.17),
    ("charter", &TIMES, 1.1, 1.07),
    ("didot", &TIMES, 1.12, 1.04),
];
/// What is added to a width: a document may be read with another font than it was written for.
const SPARE: f32 = 1.03;

/// How wide words are in letters of this look, a little more rather than less.
pub(super) fn of_words(words: &str, letters: &Letters) -> f32 {
    let name = chosen(&letters.faces).0.to_ascii_lowercase();
    let is_even = ["mono", "courier", "consolas", "menlo", "code"].iter().any(|even| name.contains(even));
    let is_serif = letters.faces.trim_end().ends_with("serif") && !letters.faces.trim_end().ends_with("sans-serif");
    // One that nobody measured is taken for a wide one of its kind.
    let known = LIKE.iter().find(|(start, ..)| name.starts_with(start)).map(|(_, signs, wide, bold)| (*signs, *wide, *bold));
    let (signs, wide, bold) = known.unwrap_or(if is_serif { (&TIMES, 1.1, 1.1) } else { (&ARIAL, 1.05, 1.08) });
    let times = if is_even { 1. } else { wide * if letters.bold { bold } else { 1. } };
    let one = |sign: char| match sign {
        // Letters as wide as they are high.
        '\u{1100}'..='\u{11FF}' | '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FF60}' | '\u{1F000}'..='\u{3FFFF}' => 1.,
        _ if is_even => 0.602,
        '\u{A0}' => f32::from(signs[0]) / 1000.,
        '—' | '…' => 1.,
        '‘' | '’' | '·' => 0.3,
        '“' | '”' | '•' => 0.4,
        sign => match (sign as usize).checked_sub(32).and_then(|at| signs.get(at)) {
            Some(wide) => f32::from(*wide) / 1000.,
            None => if sign.is_uppercase() { 0.72 } else { 0.57 },
        },
    };
    let small = letters.caps == Caps::Small;
    let large = |sign: char| if small || letters.caps == Caps::Large { sign.to_uppercase().next().unwrap_or(sign) } else { sign };
    let sum: f32 = words.chars().map(|sign| one(large(sign)) * times * if small && sign.is_lowercase() { 0.8 } else { 1. }).sum();
    (sum * letters.size + letters.apart * words.chars().count() as f32) * SPARE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::page::look::Look;

    /// The widths of the same words as a Mac draws them.
    #[test]
    fn words_are_as_wide_as_they_are_drawn_or_a_little_wider() {
        let drawn = [
            ("Arial, sans-serif", false, "Invoice 0042", 56.7),
            ("Arial, sans-serif", true, "Senior Data Engineer", 101.1),
            ("Arial, sans-serif", false, "MARCH 2024 - TODAY", 103.9),
            ("Arial, sans-serif", false, "https://example.org/work", 108.9),
            ("-apple-system, 'Helvetica Neue', Arial", false, "Invoice 0042", 56.9),
            ("-apple-system, 'Helvetica Neue', Arial", true, "Senior Data Engineer", 101.1),
            ("-apple-system, 'Helvetica Neue', Arial", false, "MARCH 2024 - TODAY", 103.5),
            ("-apple-system, 'Helvetica Neue', Arial", false, "https://example.org/work", 112.7),
            ("Georgia, serif", false, "Invoice 0042", 58.4),
            ("Georgia, serif", true, "Senior Data Engineer", 110.5),
            ("Georgia, serif", false, "MARCH 2024 - TODAY", 105.5),
            ("Georgia, serif", false, "https://example.org/work", 116.6),
            ("'Times New Roman'", false, "Invoice 0042", 52.5),
            ("'Times New Roman'", true, "Senior Data Engineer", 92.0),
            ("'Times New Roman'", false, "MARCH 2024 - TODAY", 101.2),
            ("'Times New Roman'", false, "https://example.org/work", 100.6),
            ("Verdana", false, "Invoice 0042", 65.2),
            ("Verdana", true, "Senior Data Engineer", 118.9),
            ("Verdana", false, "MARCH 2024 - TODAY", 111.3),
            ("Verdana", false, "https://example.org/work", 131.0),
            ("monospace", false, "Invoice 0042", 72.0),
            ("monospace", true, "Senior Data Engineer", 120.0),
            ("monospace", false, "MARCH 2024 - TODAY", 108.0),
            ("monospace", false, "https://example.org/work", 144.0),
        ];
        for (faces, bold, words, drawn) in &drawn {
            let letters = Letters { faces: (*faces).into(), bold: *bold, size: 10., ..Look::plain().letters };
            let wide = of_words(words, &letters);
            assert!((1. ..1.15).contains(&(wide / drawn)), "{words:?} in {faces}: {wide} for {drawn}");
        }
        let caps = |caps| of_words("Total", &Letters { caps, ..Look::plain().letters });
        assert!(caps(Caps::AsWritten) < caps(Caps::Small) && caps(Caps::Small) < caps(Caps::Large));
        assert!(of_words("한국어", &Look::plain().letters) > 36.);
    }

    #[test]
    fn a_document_is_given_a_font_that_has_a_name() {
        let first = |faces: &str| chosen(faces).0;
        assert_eq!(chosen("-apple-system, \"Helvetica Neue\", Arial, sans-serif"), ("Helvetica Neue".into(), Some("Arial".into())));
        assert_eq!(chosen("Georgia, 'Times New Roman', serif"), ("Georgia".into(), Some("Times New Roman".into())));
        assert_eq!(chosen("Arial, sans-serif"), ("Arial".into(), None), "the same again is no other font");
        assert_eq!([first("system-ui"), first("serif"), first("monospace"), first("")], ["Arial", "Times New Roman", "Courier New", "Arial"]);
        assert_eq!(eastern("Inter, 'Noto Sans KR', sans-serif").as_deref(), Some("Noto Sans KR"));
        assert_eq!(eastern("\"맑은 고딕\", Arial").as_deref(), Some("맑은 고딕"));
        assert_eq!(eastern("'Century Gothic', Arial, sans-serif"), None);
    }
}
