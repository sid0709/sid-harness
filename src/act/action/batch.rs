use super::*;
use crate::act::fill;

/// A run of actions the browser carries out without the model looking in between, and what the
/// screen should show when it is done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub actions: Vec<Action>,
    /// The model's own words for the expected screen; empty means the model asked to look first.
    pub expect: String,
    /// The plan goes on after this batch at the next look, with no check in between, whatever its
    /// `expect` says: it was cut before a click that names its control by words, for a control the
    /// actions before it are to bring.
    pub go_on: bool,
}

/// Cuts a plan into batches. A batch ends at an action the model put a check on, after `limit`
/// actions when it did not (0 for no limit), and always before and after a scroll so the
/// coordinates of what follows stay valid. With `at_uploads`, a batch also ends after an upload,
/// so the screen is verified before the page moves.
///
/// A click that commits (sends, pays, posts, deletes, makes an account, or goes on to the next
/// step) is a batch of its own: it goes out only after the screen was checked against what
/// came before it, and what follows it is for the page it leaves behind. A recorded run typed a
/// code into eight boxes and pressed Submit in the same batch, so the click went out with a
/// code that was not all in.
///
/// A fill is one action here, whatever its entries do: it is not cut, and it ends its batch, since the browser says of each
/// of its controls whether it holds what it was given, and what follows was planned for a page that does.
pub fn split_plan(actions: Vec<Action>, limit: usize, at_uploads: bool) -> Vec<Batch> {
    let mut out = Vec::new();
    let mut current: Vec<Action> = Vec::new();
    let flush = |current: &mut Vec<Action>, out: &mut Vec<Batch>, expect: &str| {
        if current.is_empty() {
            return;
        }
        out.push(Batch {
            actions: std::mem::take(current),
            expect: expect.to_string(),
            ..Default::default()
        });
    };
    let ends: Vec<bool> = (0..actions.len()).map(|at| fill::ends_at(&actions, at)).collect();
    let mut left = actions.into_iter().zip(ends).peekable();
    while let Some((action, fill_ends)) = left.next() {
        let is_scroll = matches!(action.kind, Kind::Scroll { .. });
        if is_scroll && let Some(last) = current.last() {
            let expect = last.check.clone();
            flush(&mut current, &mut out, &expect);
        }
        let next = left.peek().map(|(next, _)| &next.kind);
        // Reads out of sight that go together come with one look, and the page in view shows at most one of them: no check of theirs is asked.
        let together = action.kind.out_of_sight() && (next.is_some_and(Kind::out_of_sight) || current.last().is_some_and(|last| last.kind.out_of_sight()));
        let check = if together { String::new() } else { action.check.clone() };
        if action.entry.is_some() {
            current.push(action);
            if fill_ends {
                let expect = combined_check(&current);
                flush(&mut current, &mut out, &expect);
            }
            continue;
        }
        let is_upload = matches!(action.kind, Kind::Upload { .. });
        // A tab action is the last of its batch, since what comes after is for another page, but for what needs no page at all: three tabs
        // opened together are one batch, and so is closing one tab to go on in another.
        let goes_along = check.is_empty() && next.is_some_and(Kind::needs_no_page);
        let is_tab = action.kind.is_mail() || action.kind.leaves_page() && !goes_along;
        let commits = action.commit != Commit::None;
        if commits && let Some(last) = current.last() {
            let expect = last.check.clone();
            flush(&mut current, &mut out, &expect);
        }
        current.push(action);
        if (is_upload && at_uploads) || commits || is_tab {
            flush(&mut current, &mut out, &check);
            continue;
        }
        if !check.is_empty() || (limit > 0 && current.len() == limit) {
            flush(&mut current, &mut out, &check);
            continue;
        }
        if is_scroll {
            flush(&mut current, &mut out, &check);
        }
    }
    flush(&mut current, &mut out, "");
    out
}

/// How many fields a plan must fill on one screen before they run as one batch with one check,
/// instead of a check after each.
pub const MIN_FILLS_FOR_ONE_CHECK: usize = 2;

/// How the checks of several fields filled in one batch begin once they are combined into one
/// expected screen. A check that fails with this prefix cannot say which field was wrong.
pub const COMBINED_CHECK_PREFIX: &str = "The screen shows all of the following after the last actions: ";

/// Cuts a plan into batches for a run whose screen is checked. Up to the first upload, tab action or click that
/// commits, the plan fills a form screen by screen: the actions between two scrolls that fill at least
/// [`MIN_FILLS_FOR_ONE_CHECK`] fields run as one batch with one check, every check the model put on them combined, and
/// each scroll is a batch of its own between them. Scrolling belongs on the next look after a check, not in a batch that
/// fills several fields, and neither does the click that commits: the fields are checked first. Actions between two
/// scrolls that fill fewer fields, and everything from the first upload, tab action or commit on, are cut as
/// [`split_plan`] cuts them. Found in a recorded run: only the fields before the first scroll were checked together,
/// and each field of a form's second screen cost a look and a check of its own.
pub fn split_plan_for_checks(mut actions: Vec<Action>, limit: usize, at_uploads: bool) -> Vec<Batch> {
    drop_opening_checks(&mut actions);
    let end = actions
        .iter()
        .position(|a| a.entry.is_none() && (matches!(a.kind, Kind::Upload { .. }) || a.kind.leaves_page() || a.kind.is_mail() || a.commit != Commit::None))
        .unwrap_or(actions.len());
    let rest = actions.split_off(end);
    let mut out = Vec::new();
    let mut screen = Vec::new();
    let ends: Vec<bool> = (0..actions.len()).map(|at| fill::ends_at(&actions, at)).collect();
    for (action, fill_ends) in actions.into_iter().zip(ends) {
        if matches!(action.kind, Kind::Scroll { .. }) {
            out.extend(fills_of_a_screen(std::mem::take(&mut screen), limit, at_uploads));
            out.extend(split_plan(vec![action], limit, at_uploads));
        } else {
            screen.push(action);
            if fill_ends {
                out.extend(fills_of_a_screen(std::mem::take(&mut screen), limit, at_uploads));
            }
        }
    }
    out.extend(fills_of_a_screen(screen, limit, at_uploads));
    out.extend(split_plan(rest, limit, at_uploads));
    out
}

/// The actions of one screen of a form: one batch with one check when they fill at least
/// [`MIN_FILLS_FOR_ONE_CHECK`] fields and the model put a check on any of them, else cut as [`split_plan`] cuts them.
fn fills_of_a_screen(actions: Vec<Action>, limit: usize, at_uploads: bool) -> Vec<Batch> {
    // A list chosen in is a field filled like a box typed in: it is read back by what it shows.
    let fills = actions.iter().filter(|a| matches!(a.kind, Kind::Type { .. } | Kind::Choose { .. })).count();
    if fills >= MIN_FILLS_FOR_ONE_CHECK {
        let expect = combined_check(&actions);
        if !expect.is_empty() {
            return vec![Batch { actions, expect, ..Default::default() }];
        }
    }
    split_plan(actions, limit, at_uploads)
}

/// Takes the check off a click that only readies the control the next action works in: a click that
/// opens a list the next action chooses in, and a click whose check only says a box has the keyboard
/// when the next action types or presses keys there. The choice, or the typing, is the check ("no row
/// of the list is ..." when the list did not open; typing that no box takes fails, and what the box
/// then holds is checked), and a batch cut at the click costs a whole look for something that is not
/// true any more once the next action has run, so a combined check of the batch could never be met.
/// Found in recorded runs: every dropdown of an application cost two looks and two checks, one of them
/// for a list that was closed again; and a required box of a careers form was clicked six times, each
/// time with the check "the field is focused", which a focus ring moves too few pixels of the screen to
/// show: the screen "did not change", the typing after the click was dropped every time, and the run
/// ended stuck with the number it was to type in hand (`20261029-125153`).
pub fn drop_opening_checks(actions: &mut [Action]) {
    for at in 0..actions.len().saturating_sub(1) {
        // What a fill names is its own to find: no click before it readies a control of its.
        if !matches!(actions[at].kind, Kind::Click { .. }) || actions[at].commit != Commit::None || actions[at + 1].entry.is_some() {
            continue;
        }
        let opens = matches!(actions[at + 1].kind, Kind::Choose { .. });
        let readies = matches!(actions[at + 1].kind, Kind::Type { .. } | Kind::Key { .. }) && is_focus_check(&actions[at].check);
        if opens || readies {
            actions[at].check.clear();
        }
    }
}

/// Whether a check says only where the keyboard is: the harness's own `focused` test. Such a check is true only until
/// the next click, or the typing that moves the keyboard on. A check in the model's own words about the keyboard is not
/// recognised here by its words: the checker is told, with every expectation, not to count a claim about the focus
/// when several things are expected together (`verify.rs`), and the prompt asks for `[n] focused` for this.
fn is_focus_check(check: &str) -> bool {
    crate::check::Check::parse(check).is_some_and(|check| check.test == crate::check::Test::Focused)
}

/// What the checker reads after a batch that fills several fields: the checks the model set on
/// them that are still true when the batch is done, in one sentence. That a click focused a box is
/// true only until the next click, or the typing that moves the keyboard on: with the eight boxes
/// of a code, a sentence that named each box as focused could never be true, and the checker said
/// so of a code that was all in.
fn combined_check(actions: &[Action]) -> String {
    let parts: Vec<&str> = actions.iter().map(|a| a.check.trim()).filter(|c| !c.is_empty() && !is_focus_check(c)).collect();
    match parts.len() {
        0 => String::new(),
        1 => parts[0].to_string(),
        _ => format!("{COMBINED_CHECK_PREFIX}{}", parts.join("; ")),
    }
}
