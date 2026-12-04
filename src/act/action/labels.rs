/// The least a label may have, once its words are read, to agree with another: a label of a
/// letter or two would begin too many others.
pub const MIN_LABEL_AGREE_CHARS: usize = 3;
/// A beginning long enough to agree in the middle of a word: both the model's label and the
/// page's are cut short at a fixed length, which falls where it falls.
pub const LONG_LABEL_AGREE_CHARS: usize = 24;

/// A label as words only: lower case, with every run of anything but a letter or a digit made
/// one space, so case, spacing and punctuation (a required mark, a colon) do not count.
pub fn label_words(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut space = false;
    for c in label.to_lowercase().chars() {
        if c.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        } else {
            space = true;
        }
    }
    out
}

/// Whether two labels name the same control: the same words, or one begins with the other's
/// words, since the model writes a long question in a few words and a page's own label is cut
/// short. Neither may be empty or too short.
pub fn labels_agree(a: &str, b: &str) -> bool {
    let (a, b) = (label_words(a), label_words(b));
    if a.len() < MIN_LABEL_AGREE_CHARS || b.len() < MIN_LABEL_AGREE_CHARS {
        return false;
    }
    a == b || begins_with_words(&a, &b) || begins_with_words(&b, &a)
}

/// Whether two labels have anything in common: a word, or one inside the other as whole words.
/// The loosest agreement there is, for telling a label that names another control altogether
/// ("Role Description" for a button called "Add Another") from one that only words the same
/// control differently ("the search box" for "Search"). A script that does not separate its
/// words (Chinese, Japanese) is compared by the text itself. Nothing to compare agrees.
pub fn labels_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (label_words(a), label_words(b));
    if a.is_empty() || b.is_empty() {
        return true;
    }
    let spaced = |text: &str| text.chars().any(|c| c.is_ascii_alphabetic());
    if !spaced(&a) || !spaced(&b) {
        return a.contains(&b) || b.contains(&a);
    }
    if format!(" {a} ").contains(&format!(" {b} ")) || format!(" {b} ").contains(&format!(" {a} ")) {
        return true;
    }
    // A one-letter word ("a", "2") is in too many labels to say anything, unless it is all there is.
    let words = |text: &str| -> Vec<String> {
        let all: Vec<String> = text.split(' ').map(str::to_string).collect();
        let long: Vec<String> = all.iter().filter(|word| word.chars().count() > 1).cloned().collect();
        if long.is_empty() { all } else { long }
    };
    let (wa, wb) = (words(&a), words(&b));
    wa.iter().any(|word| wb.contains(word))
}

/// Whether the text starts with the whole words of the prefix, or with a long enough prefix
/// wherever it was cut.
fn begins_with_words(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix) && (text.len() == prefix.len() || text.as_bytes()[prefix.len()] == b' ' || prefix.len() >= LONG_LABEL_AGREE_CHARS)
}
