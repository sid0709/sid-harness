use super::*;

/// What the person sees while the draft of a document is read against the request, before it is written.
pub const DRAFT_PASS_MESSAGE: &str = "Checking the draft against the request before writing it.";
/// The shortest paste that is a document, read before it is written; a few words are not.
const MIN_DRAFT_CHARS: usize = 300;
/// The start of the key of the question whether the draft speaks against a requirement: `d1`, `d2`, ...
const ASK_DRAFT_PREFIX: &str = "d";
/// The key of the question how much of the draft is left unknown, asked when the run read pages out of sight.
const ASK_UNKNOWN: &str = "u1";
/// What a draft does with a requirement (`draft_questions`). Only what the draft can mend sends it back: a run of 2026-12-10 was sent
/// back for "find the AI 평가표 page" and "read the prompt column", which no draft holds, and wrote the whole record again (34 s).
const DRAFT_MISSING: &str = "missing";
const DRAFT_WRONG: &str = "wrong";
const DRAFT_NOT_HELD: &str = "not_held";
const DRAFT_MEETS: &str = "meets";
const DRAFT_MENDABLE: [&str; 2] = [DRAFT_MISSING, DRAFT_WRONG];
/// How much of a draft is left unknown (`ASK_UNKNOWN`). Only a whole part sends it back: the run of 2026-12-08 left a whole column of
/// specifications "not confirmed" that its pages held; the one of 2026-12-10 left a weight and a count of ports, which no page it read
/// gave, and wrote them as unknown again after it was sent back.
const UNKNOWN_NONE: &str = "none";
const UNKNOWN_DETAIL: &str = "detail";
const UNKNOWN_PART: &str = "part";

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
            let options = BTreeMap::from([
                (UNKNOWN_NONE.to_string(), "None of it: the draft says what each thing it lists is.".to_string()),
                (UNKNOWN_DETAIL.to_string(), "A detail or two.".to_string()),
                (UNKNOWN_PART.to_string(), "A whole part: a column of a table, most of the items, or a section.".to_string()),
            ]);
            questions.insert(ASK_UNKNOWN.to_string(), Question::choice("How much of what this draft lists does it leave as unknown, not confirmed, not checked or not found (in whatever language it is written, such as \"미확인\"), or empty or a dash for want of it?", options));
        }
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions, rule: "draft" });
        s.pending_calls.push(ModelCall::decision("the draft about to be written meets the request", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        let gaps: Vec<String> = requirements
            .iter()
            .enumerate()
            .filter(|(at, _)| names(verdicts.answers.get(&draft_key(*at)), &DRAFT_MENDABLE))
            .map(|(_, requirement)| requirement.clone())
            .collect();
        let unknown = read && names(verdicts.answers.get(ASK_UNKNOWN), &[UNKNOWN_PART]);
        let mut faults = Vec::new();
        if !gaps.is_empty() {
            faults.push(format!("against what the request asks the written result to hold, the draft does not meet these yet: {}", quoted(&gaps)));
        }
        if unknown {
            faults.push("it leaves a whole part as not known or not confirmed, while this run read pages out of sight that may hold it (they are in your history, or read them again): fill in what they show, and keep \"not confirmed\" only for what none of them shows".to_string());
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

/// Whether an answer names one of `kinds` as likely: their probabilities together at `GAP_AT` or more, or a choice of one of them;
/// an answer given as to a yes/no question, by its probability. No answer names none.
fn names(answer: Option<&crate::ports::Answer>, kinds: &[&str]) -> bool {
    let Some(answer) = answer else { return false };
    if !answer.probabilities.is_empty() {
        return kinds.iter().map(|kind| answer.probabilities.get(*kind).copied().unwrap_or(0.0)).sum::<f64>() >= GAP_AT;
    }
    if let Some(choice) = answer.choice.as_deref() {
        return kinds.contains(&choice);
    }
    answer.probability.is_some_and(|yes| yes >= GAP_AT)
}

/// The text a script writes, when it carries one: its first template literal of `MIN_DRAFT_CHARS` or more, as a skill's write sets the
/// document it sends (the Notion skill's `MD`). A script that only reads carries no such text.
fn written_text(source: &str) -> Option<String> {
    source.split('`').skip(1).step_by(2).find(|part| part.chars().count() >= MIN_DRAFT_CHARS).map(str::to_string)
}

fn draft_key(at: usize) -> String {
    format!("{ASK_DRAFT_PREFIX}{}", at + 1)
}

/// One question for each requirement: what does the draft do with it? It leaves out a part of what it asks the written result to
/// hold, or holds part of it wrong (both mendable in the draft); it is about something a draft does not hold (where the result goes,
/// what the run must not do, a step of how it goes, the answer at the end); or the draft meets it.
fn draft_questions(requirements: &[String]) -> BTreeMap<String, Question> {
    let options = BTreeMap::from([
        (DRAFT_MISSING.to_string(), "The draft leaves out a part of what this asks the written result to hold.".to_string()),
        (DRAFT_WRONG.to_string(), "The draft holds part of it wrong: a value, an item outside what is asked, or its parts in another order than the one asked.".to_string()),
        (DRAFT_NOT_HELD.to_string(), "It is about something a draft does not hold: where the result goes, what the run must not do, a step of how the run goes (find, open, read something), or the answer the run gives at its end.".to_string()),
        (DRAFT_MEETS.to_string(), "The draft meets it.".to_string()),
    ]);
    requirements
        .iter()
        .enumerate()
        .map(|(at, requirement)| {
            (
                draft_key(at),
                Question::choice(
                    format!("What does this draft do with this, which the request asks for: {requirement:?}? Judge it as the person's own words above put it, with any way they allow when something cannot be done."),
                    options.clone(),
                ),
            )
        })
        .collect()
}
