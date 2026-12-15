//! The keys of a key action as the hand's own platform presses them. The model writes a PC's chords (Control+z, Control+End);
//! on a Mac those do nothing in a page, or something else. A run spent eight minutes pressing Control+Shift+End and Backspace to
//! clear a section, and each press took one character away (2026-12-10). On a Mac the harness turns them into the Mac's chords
//! before they go out (`act::verify::plan`), and the browser presses those as a Mac keyboard would (Sid's `input.rs`).

/// The keys as the hand presses them: a Mac's chords on a Mac, the keys as written elsewhere. The harness runs in the browser
/// that acts, so its platform is the hand's.
pub fn for_hand(keys: &str) -> String {
    if cfg!(target_os = "macos") { mac(keys) } else { keys.to_string() }
}

/// The keys with each PC chord made a Mac's: Control+End goes to the end of the document as Meta+ArrowDown, Control+ArrowLeft a
/// word back as Alt+ArrowLeft, Control+Backspace takes a word as Alt+Backspace, Control+y redoes as Meta+Shift+z, and any other
/// Control chord is the same chord with Meta. Keys with no Control, Control with Meta already, and Control+Tab stay as they are.
pub fn mac(keys: &str) -> String {
    keys.split_whitespace().map(mac_chord).collect::<Vec<_>>().join(" ")
}

fn mac_chord(chord: &str) -> String {
    let parts: Vec<&str> = chord.split('+').filter(|part| !part.is_empty()).collect();
    let Some((key, held)) = parts.split_last() else { return chord.to_string() };
    let has = |names: &[&str]| held.iter().any(|part| names.contains(&part.to_ascii_lowercase().as_str()));
    let control = has(&["control", "ctrl"]);
    if !control || has(&["meta", "cmd", "command"]) || key.eq_ignore_ascii_case("tab") {
        return chord.to_string();
    }
    let shift = if has(&["shift"]) { "Shift+" } else { "" };
    let alt = if has(&["alt", "option"]) { "Alt+" } else { "" };
    match key.to_ascii_lowercase().as_str() {
        "end" => format!("Meta+{shift}ArrowDown"),
        "home" => format!("Meta+{shift}ArrowUp"),
        "arrowleft" | "left" => format!("Alt+{shift}ArrowLeft"),
        "arrowright" | "right" => format!("Alt+{shift}ArrowRight"),
        "arrowup" | "up" => format!("Alt+{shift}ArrowUp"),
        "arrowdown" | "down" => format!("Alt+{shift}ArrowDown"),
        "backspace" => "Alt+Backspace".to_string(),
        "delete" => "Alt+Delete".to_string(),
        "y" if shift.is_empty() => "Meta+Shift+z".to_string(),
        _ => format!("Meta+{alt}{shift}{key}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pcs_chords_are_pressed_as_a_macs() {
        assert_eq!(mac("Control+Shift+End Backspace"), "Meta+Shift+ArrowDown Backspace");
        assert_eq!(mac("Control+End"), "Meta+ArrowDown");
        assert_eq!(mac("Control+Home Control+Shift+Home"), "Meta+ArrowUp Meta+Shift+ArrowUp");
        assert_eq!(mac("Control+a Backspace"), "Meta+a Backspace");
        assert_eq!(mac("Control+z Control+y Control+Shift+z"), "Meta+z Meta+Shift+z Meta+Shift+z");
        assert_eq!(mac("Ctrl+ArrowLeft Control+Shift+Right"), "Alt+ArrowLeft Alt+Shift+ArrowRight");
        assert_eq!(mac("Control+Backspace"), "Alt+Backspace");
        assert_eq!(mac("Control+Enter Control+k"), "Meta+Enter Meta+k");
    }

    #[test]
    fn keys_that_are_no_pc_chord_stay_as_they_are() {
        for keys in ["Enter", "Escape", "Shift+Home", "End", "Meta+a", "Meta+Shift+ArrowDown", "Control+Tab", "Alt+ArrowLeft", "Shift+Control+Meta+z"] {
            assert_eq!(mac(keys), keys);
        }
    }
}
