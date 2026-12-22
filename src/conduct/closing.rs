//! What the person is told as a run ends: its answer, what nobody could confirm of it, and that it ended at a limit.

use crate::run::{Status, Step};
use crate::task::StopReason;
use crate::words::{phrase, t};

/// The longest a requirement is quoted: one the request did not take apart is the whole of it.
const MAX_REQUIREMENT_CHARS: usize = 200;

/// The run's last words: its answer, else what stands in its way, else its own last line. Under a "done", what the check of it
/// could not confirm (`gate::hold_done`): the person reads the answer and not the run, and until 2026-12-21 heard nothing of it.
pub(super) fn message(step: &Step) -> String {
    let limit = limit(step);
    if let Some(limit) = limit
        && step.answer.as_ref().is_none_or(|answer| answer.trim().is_empty())
    {
        return limit.into();
    }
    let said = outcome(step);
    // What a run had found is put under this message, and the message is made of both again (`checkpoint::recover`).
    match caveat(step).or_else(|| limit.filter(|limit| !said.contains(limit)).map(str::to_owned)) {
        Some(caveat) => format!("{said}\n\n{caveat}"),
        None => said,
    }
}

/// What the person is told of a run that ended for having used up what it may use, under the best answer it had: without it the
/// answer read as the whole of what they asked for. `None` for a run that ended for anything else.
fn limit(step: &Step) -> Option<&'static str> {
    Some(match step.stop.as_ref().filter(|_| step.status != Status::Done)?.reason {
        StopReason::CostLimit => t("This task reached the most one task may cost, so Sid stopped here. Ask Sid to go on for the rest."),
        StopReason::TimeLimit => t("The time for this task is up, so Sid stopped here. Ask Sid to go on for the rest."),
        StopReason::StepLimit => t("This task took too many steps, so Sid stopped here. Ask Sid to go on for the rest."),
        StopReason::TokenLimit => t("The task used up the tokens a scheduled task may use."),
        _ => return None,
    })
}

fn outcome(step: &Step) -> String {
    step.answer
        .clone()
        .filter(|answer| !answer.trim().is_empty())
        .or_else(|| {
            step.stop.as_ref().map(|stop| {
                [stop.problem.as_str(), &stop.action]
                    .join(" ")
                    .trim()
                    .to_owned()
            })
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| {
            if !step.message.trim().is_empty() {
                step.message.clone()
            } else if step.status == Status::Done {
                t("Done.").into()
            } else {
                t("Sid could not continue.").into()
            }
        })
}

/// What the person should know before they trust a "done": the requirements the check could not confirm, in the request's own
/// words, or that there was no check. `None` for a "done" it confirmed, and for a run that did not end in one.
fn caveat(step: &Step) -> Option<String> {
    let report = step.report.as_ref().filter(|_| step.status == Status::Done)?;
    if report.unchecked {
        return Some(t("Sid could not check this result against your request.").into());
    }
    let items: Vec<String> = report
        .not_confirmed
        .iter()
        .map(|requirement| {
            let requirement = requirement.trim();
            let clipped = crate::model::clip_text(requirement, MAX_REQUIREMENT_CHARS);
            if clipped.len() < requirement.len() { format!("{clipped}…") } else { clipped }
        })
        .collect();
    match items.as_slice() {
        [] => None,
        [one] => Some(phrase("Sid could not confirm this: {}", &[one])),
        _ => {
            let list = items.iter().map(|item| format!("- {item}")).collect::<Vec<_>>().join("\n");
            Some(phrase("Sid could not confirm these:\n{}", &[&list]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Report;
    use crate::run::StopInfo;
    use crate::task::StopReason;

    fn done(answer: Option<&str>, report: Report) -> Step {
        Step { status: Status::Done, message: "Written.".into(), answer: answer.map(str::to_owned), report: Some(report), ..Default::default() }
    }

    #[test]
    fn what_the_check_of_a_done_could_not_confirm_is_told_under_its_answer() {
        let one = Report { not_confirmed: vec!["with the person's name".into()], ..Default::default() };
        assert_eq!(message(&done(Some("The form was sent."), one)), "The form was sent.\n\nSid could not confirm this: with the person's name");
        let two = Report { not_confirmed: vec!["the price".into(), "the date".into()], ..Default::default() };
        assert_eq!(message(&done(None, two)), "Written.\n\nSid could not confirm these:\n- the price\n- the date");
        assert_eq!(message(&done(Some("Sent."), Report { unchecked: true, ..Default::default() })), "Sent.\n\nSid could not check this result against your request.");
        assert_eq!(message(&done(Some("Sent."), Report::default())), "Sent.");
    }

    #[test]
    fn a_request_nobody_took_apart_is_not_quoted_whole() {
        let step = done(Some("Sent."), Report { not_confirmed: vec!["가".repeat(500)], ..Default::default() });
        assert_eq!(message(&step), format!("Sent.\n\nSid could not confirm this: {}…", "가".repeat(MAX_REQUIREMENT_CHARS)));
    }

    #[test]
    fn a_run_that_did_not_end_in_a_done_says_what_stands_in_its_way() {
        let stop = StopInfo { reason: StopReason::PageProblem, problem: "The page is gone.".into(), action: "Open it again.".into() };
        let report = Report { not_confirmed: vec!["the price".into()], ..Default::default() };
        let step = Step { status: Status::Stuck, message: "No page.".into(), stop: Some(stop), report: Some(report), ..Default::default() };
        assert_eq!(message(&step), "The page is gone. Open it again.");
    }

    #[test]
    fn a_run_that_ended_at_a_limit_says_so_under_the_best_answer_it_had() {
        let ended = |reason, answer: Option<&str>| {
            let stop = StopInfo { reason, problem: "The run stopped with the best answer it had.".into(), action: "Let it go on.".into() };
            message(&Step { status: Status::Stuck, message: "Used up.".into(), answer: answer.map(str::to_owned), stop: Some(stop), ..Default::default() })
        };
        let spent = "This task reached the most one task may cost, so Sid stopped here. Ask Sid to go on for the rest.";
        assert_eq!(ended(StopReason::CostLimit, Some("Two of three are booked.")), format!("Two of three are booked.\n\n{spent}"));
        assert_eq!(ended(StopReason::CostLimit, None), spent);
        let found = format!("{spent}\n\nFound so far: two.");
        assert_eq!(ended(StopReason::CostLimit, Some(&found)), found, "said once");
        assert_eq!(ended(StopReason::TokenLimit, Some("Read four.")), "Read four.\n\nThe task used up the tokens a scheduled task may use.");
        assert!(ended(StopReason::StepLimit, Some("Read four.")).contains("too many steps") && ended(StopReason::TimeLimit, None).contains("time for this task is up"));
    }
}
