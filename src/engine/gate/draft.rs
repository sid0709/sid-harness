use super::*;

/// What the person sees while the draft of a document is read against the request, before it is written.
pub const DRAFT_PASS_MESSAGE: &str = "Checking the draft against the request before writing it.";
/// The shortest paste that is a document, read before it is written; a few words are not.
const MIN_DRAFT_CHARS: usize = 300;
/// The start of the key of the question whether the draft speaks against a requirement: `d1`, `d2`, ...
const ASK_DRAFT_PREFIX: &str = "d";
/// The key of the question whether the draft leaves something as not known, asked when the run read pages out of sight.
const ASK_UNKNOWN: &str = "u1";

impl Agent {
    /// Reads the draft of a document the plan writes, a paste (`Kind::Paste`) or the text a script carries (`written_text`), against
    /// what the request asks for, before it is written, once a run. A section out of the order asked, or a part left out, is mended in
    /// the draft at the cost of a step; once written, the page must be mended where it stands, block after block. A run wrote a record
    /// with its table before its process, was sent back at its "done", and changed the page eleven times. What the draft is checked for
    /// is what something shown speaks against, as for a "done" (`hold_done`): a requirement about where it goes, what the run must not
    /// do or how it goes is no fault of a draft. A draft that leaves things as not known, from a run that read pages out of sight, is
    /// sent back too: a run wrote "not confirmed" of specifications that the pages it had read held (2026-12-10).
    pub(super) fn hold_draft(&self, s: &mut Session, planned: &[Action]) -> Option<String> {
        if s.draft_checked || !self.checks_on(s) {
            return None;
        }
        let (text, table) = planned.iter().find_map(|action| match &action.kind {
            Kind::Paste { text, table, find, .. } if find.is_empty() && text.chars().count() >= MIN_DRAFT_CHARS => Some((text.clone(), table.clone())),
            Kind::Eval { source, .. } => written_text(source).map(|text| (text, Vec::new())),
            _ => None,
        })?;
        let decider = self.decider_for(s)?;
        s.draft_checked = true;
        let requirements = s.task.requirements_or_goal();
        let read = !s.read_pages.is_empty();
        let rows: String = table.iter().map(|row| format!("\n| {} |", row.join(" | "))).collect();
        let state = vec![
            Part::Text(format!("The person's request, in their own words: {:?}", s.task.goal.trim())),
            Part::Text(format!("The run is about to write this into the page, as Markdown, as the written result:\n{text}{rows}")),
        ];
        let mut questions = draft_questions(&requirements);
        if read {
            questions.insert(ASK_UNKNOWN.to_string(), Question::yes_no("Does this draft say of something it lists that it is unknown, not confirmed, not checked or not found, or leave its place empty or a dash for want of it, in whatever language the draft is written (such as \"미확인\")? Answer no when the draft says what each thing it lists is."));
        }
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions, rule: "draft" });
        s.pending_calls.push(ModelCall::decision("the draft about to be written meets the request", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        let gaps: Vec<String> = requirements
            .iter()
            .enumerate()
            .filter(|(at, _)| verdicts.yes(&draft_key(*at)).is_some_and(|against| against >= GAP_AT))
            .map(|(_, requirement)| requirement.clone())
            .collect();
        let unknown = read && verdicts.yes(ASK_UNKNOWN).is_some_and(|yes| yes >= GAP_AT);
        let mut faults = Vec::new();
        if !gaps.is_empty() {
            faults.push(format!("against what the request asks the written result to hold, the draft does not meet these yet: {}", quoted(&gaps)));
        }
        if unknown {
            faults.push("it leaves things as not known or not confirmed, while this run read pages out of sight that may hold them (they are in your history, or read them again): fill in what they show, and keep \"not confirmed\" only for what none of them shows".to_string());
        }
        if faults.is_empty() {
            return None;
        }
        Some(format!(
            "Before it is written, a checker read your draft: {}. Nothing was written. Mend the draft (the order of its parts, a part left out, a part that is wrong), then write the whole of it again.",
            faults.join("; and ")
        ))
    }
}

/// The text a script writes, when it carries one: its first template literal of `MIN_DRAFT_CHARS` or more, as a skill's write sets the
/// document it sends (the Notion skill's `MD`). A script that only reads carries no such text.
fn written_text(source: &str) -> Option<String> {
    source.split('`').skip(1).step_by(2).find(|part| part.chars().count() >= MIN_DRAFT_CHARS).map(str::to_string)
}

fn draft_key(at: usize) -> String {
    format!("{ASK_DRAFT_PREFIX}{}", at + 1)
}

/// One question for each requirement: does the draft speak against it? Yes is for a part of what the written result is to hold that the
/// draft leaves out or gets wrong, an item outside what is asked, or parts in another order than the one asked; no is for a draft that meets
/// it, and for a requirement about something a draft does not hold.
fn draft_questions(requirements: &[String]) -> BTreeMap<String, Question> {
    requirements
        .iter()
        .enumerate()
        .map(|(at, requirement)| {
            (
                draft_key(at),
                Question::yes_no(format!(
                    "Does this draft speak against this, which the request asks for: {requirement:?}? Judge it as the person's own words above put it, with any way they allow when something cannot be done. Answer yes when the draft leaves out or gets wrong a part of what it asks the written result to hold, holds an item outside what is asked, or puts its parts in another order than the one asked. Answer no when the draft meets it, or when it is about something a draft does not hold: where the result goes, what the run must not do, a step of how it goes, or the answer the run gives at its end."
                )),
            )
        })
        .collect()
}
