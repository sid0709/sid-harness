//! What is asked of each look, with the answer that is known, and the count of what came back.

use std::{collections::BTreeMap, fmt, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sid_harness::ports::{Decision, Part, Question, Verdicts};

use crate::recorded::{Line, Look};

/// The most questions one look is asked, and the most controls a pick is made from.
const FACTS: usize = 4;
const CONTROLS: usize = 60;
/// The roles a person presses.
const PRESSED: &[&str] = &["link", "button", "checkbox", "radio", "tab", "option", "switch", "menuitem", "clickable", "combobox", "textbox"];

/// The questions put to the model about one look.
pub struct Asked {
    look: Look,
    questions: BTreeMap<String, Question>,
    /// The right answer to each, by its key: `yes`, `no`, or the option.
    pub right: BTreeMap<String, String>,
    /// Whether the page's words go with the picture.
    with_words: bool,
}

impl Asked {
    pub fn decision(&self) -> Decision {
        let mut state = Vec::new();
        if self.with_words {
            let lines: String = self.look.shown.iter().filter(|line| !line.name.is_empty()).map(|line| format!("{}\n", told(line))).collect();
            state.push(Part::Text(format!("The task: {}\n\nWhat is done so far: {}\n\nThe page, as far as it is on the screen:\n{lines}", self.look.task, self.look.notes)));
        } else {
            state.push(Part::Text("A screenshot of a web page.".into()));
        }
        if let Ok(bytes) = std::fs::read(&self.look.picture) {
            state.push(Part::Image(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes))));
        }
        Decision { state, questions: self.questions.clone(), rule: "replay" }
    }
}

fn told(line: &Line) -> String {
    let value = if line.value.is_empty() { String::new() } else { format!(" holding {:?}", line.value) };
    format!("{} {:?}{value} {}", line.role, line.name, line.states.join(" ")).trim_end().to_owned()
}

/// A thing the map knows of a look, and what the model is asked of it.
struct Fact {
    kind: &'static str,
    question: String,
    holds: bool,
}

/// Looks spread evenly over the runs, at most `most` of those `fit` takes.
fn spread<T>(looks: &[Look], most: usize, fit: impl Fn(usize, &Look) -> Option<T>) -> Vec<T> {
    let fitting: Vec<T> = looks.iter().enumerate().filter_map(|(at, look)| fit(at, look)).collect();
    let every = fitting.len().div_ceil(most.max(1)).max(1);
    fitting.into_iter().step_by(every).collect()
}

/// Questions about the screenshot alone. Half of them are put so that the answer is no, with a value or words of another place.
pub fn pictures(looks: &[Look], most: usize) -> Vec<Asked> {
    spread(looks, most, |at, look| {
        // A dialog may lie over what the map says is on the screen.
        if look.shown.iter().any(|line| line.role.ends_with("dialog")) {
            return None;
        }
        let other = &looks[(at + looks.len() / 2) % looks.len()];
        let facts = facts(at, look, other);
        let (mut questions, mut right) = (BTreeMap::new(), BTreeMap::new());
        for (n, fact) in facts.into_iter().take(FACTS).enumerate() {
            let key = format!("{}{n}", fact.kind);
            questions.insert(key.clone(), Question::yes_no(fact.question));
            right.insert(key, if fact.holds { "yes" } else { "no" }.to_owned());
        }
        (!questions.is_empty()).then(|| Asked { look: look.clone(), questions, right, with_words: false })
    })
}

fn facts(at: usize, look: &Look, other: &Look) -> Vec<Fact> {
    let plain = |text: &str| (2..=60).contains(&text.chars().count()) && !text.contains('…');
    let mut out = Vec::new();
    let once = |line: &&Line| look.shown.iter().filter(|known| known.name == line.name).count() == 1;
    for (n, line) in look.shown.iter().filter(|line| ["textbox", "combobox"].contains(&line.role.as_str()) && plain(&line.name) && plain(&line.value)).filter(once).enumerate() {
        let holds = (at + n) % 2 == 0;
        let value = if holds { line.value.clone() } else { changed(&line.value) };
        out.push(Fact { kind: "field", question: format!("Does the field labelled {:?} hold exactly {value:?}?", line.name), holds });
    }
    for line in look.shown.iter().filter(|line| ["checkbox", "radio", "switch"].contains(&line.role.as_str()) && plain(&line.name)).filter(once) {
        out.push(Fact { kind: "box", question: format!("Is the box, button or switch labelled {:?} ticked, chosen or on?", line.name), holds: line.states.iter().any(|state| state == "checked") });
    }
    let named = |look: &Look, n: usize| look.shown.iter().filter(|line| ["button", "heading", "link"].contains(&line.role.as_str()) && plain(&line.name)).nth(n).map(|line| line.name.clone());
    let there = |words: &str| look.shown.iter().any(|line| line.name.contains(words) || line.value.contains(words));
    for n in 0..2 {
        let holds = (at + n) % 2 == 1;
        let words = if holds { named(look, at % 7 + n) } else { named(other, at % 5 + n).filter(|words| !there(words)) };
        out.extend(words.map(|words| Fact { kind: "words", question: format!("Do the words {words:?} stand on the screen?"), holds }));
    }
    // One of each kind before a second of any.
    let mut seen = BTreeMap::new();
    let mut order: Vec<(usize, Fact)> = out.into_iter().map(|fact| {
        let nth = seen.entry(fact.kind).or_insert(0);
        *nth += 1;
        (*nth, fact)
    }).collect();
    order.sort_by_key(|(nth, _)| *nth);
    order.into_iter().map(|(_, fact)| fact).collect()
}

/// The value with one sign of it another, as a wrong entry looks.
fn changed(value: &str) -> String {
    let at = value.chars().count() / 2;
    value.chars().enumerate().map(|(n, c)| match c {
        _ if n != at => c,
        '0'..='8' => char::from(c as u8 + 1),
        '9' => '3',
        'e' | 'E' => 'o',
        _ => 'e',
    }).collect()
}

/// The control to press next, out of those on the screen, at the looks where the driving model pressed one of them.
pub fn picks(looks: &[Look], most: usize) -> Vec<Asked> {
    spread(looks, most, |_, look| {
        let controls: Vec<&Line> = look.shown.iter().filter(|line| PRESSED.contains(&line.role.as_str()) && !line.name.is_empty()).collect();
        let clicked = look.clicked?;
        let at = controls.iter().position(|line| line.number == clicked)?;
        // The ones around it, wherever it stands among them.
        let from = (at / CONTROLS) * CONTROLS;
        let near = &controls[from..controls.len().min(from + CONTROLS)];
        if near.len() < 2 {
            return None;
        }
        let options = near.iter().map(|line| (format!("c{}", line.number), told(line))).collect();
        let question = Question::choice("Which control of the page is to be pressed next, to move the task on from where it stands?", options);
        Some(Asked { look: look.clone(), questions: [("pick".to_owned(), question)].into(), right: [("pick".to_owned(), format!("c{clicked}"))].into(), with_words: true })
    })
}

/// How the answers came out, by kind of question.
#[derive(Default)]
pub struct Tally {
    kinds: BTreeMap<String, Kind>,
    /// By how sure the model said it was, in tenths from a half up: how many, and how many right.
    sure: BTreeMap<usize, (usize, usize)>,
    waits: Vec<Duration>,
    cost: f64,
    errors: BTreeMap<String, usize>,
    lately: bool,
}

#[derive(Default)]
struct Kind {
    asked: usize,
    right: usize,
    /// Said yes where the answer is no.
    wrong_yes: usize,
}

impl Tally {
    pub fn add(&mut self, look: &Asked, verdicts: &Verdicts) {
        self.lately = false;
        self.waits.push(verdicts.latency);
        self.cost += verdicts.usage.cost;
        for (key, right) in &look.right {
            let (said, sure) = match (verdicts.yes(key), verdicts.choice(key)) {
                (Some(yes), _) => (if yes >= 0.5 { "yes" } else { "no" }.to_owned(), yes.max(1. - yes)),
                (None, Some(choice)) => (choice.to_owned(), verdicts.answers[key].probabilities.get(choice).copied().unwrap_or(0.)),
                (None, None) => continue,
            };
            let kind = self.kinds.entry(key.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned()).or_default();
            kind.asked += 1;
            kind.right += usize::from(said == *right);
            kind.wrong_yes += usize::from(said == "yes" && right == "no");
            let step = self.sure.entry((sure * 10.).floor().min(9.) as usize).or_default();
            step.0 += 1;
            step.1 += usize::from(said == *right);
        }
    }

    pub fn failed(&mut self, why: &str) {
        self.lately = true;
        *self.errors.entry(why.chars().take(120).collect()).or_default() += 1;
    }

    pub fn refused_lately(&self) -> bool {
        self.lately
    }
}

impl fmt::Display for Tally {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, kind) in &self.kinds {
            writeln!(out, "{name:<6} {} of {} right ({:.0}%), said yes wrongly {} times", kind.right, kind.asked, 100. * kind.right as f64 / kind.asked.max(1) as f64, kind.wrong_yes)?;
        }
        for (step, (asked, right)) in &self.sure {
            writeln!(out, "  as sure as {:.1} to {:.1}: {right} of {asked} right", *step as f64 / 10., (*step + 1) as f64 / 10.)?;
        }
        let mut waits = self.waits.clone();
        waits.sort();
        let at = |share: f64| waits.get(((waits.len() as f64 - 1.) * share).max(0.) as usize).map_or(0, Duration::as_millis);
        writeln!(out, "answers in {} ms at the middle and {} ms at the ninth tenth; ${:.4} in all", at(0.5), at(0.9), self.cost)?;
        for (why, times) in &self.errors {
            writeln!(out, "failed {times} times: {why}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sid_harness::ports::Answer;

    fn line(role: &str, number: u32, name: &str, value: &str, states: &[&str]) -> Line {
        Line { role: role.into(), number, name: name.into(), value: value.into(), states: states.iter().map(|state| state.to_string()).collect() }
    }

    fn look(clicked: Option<u32>) -> Look {
        let shown = vec![line("heading", 1, "Delivery", "", &[]), line("textbox", 2, "Street", "12 River Lane", &[]), line("checkbox", 3, "Gift", "", &["checked"]), line("button", 4, "Go on", "", &[])];
        Look { shown, clicked, task: "Order it.".into(), ..Look::default() }
    }

    #[test]
    fn a_question_about_a_picture_is_put_with_its_answer_and_as_often_wrongly() {
        let looks = vec![look(None), look(None)];
        let asked = pictures(&looks, 10);
        assert_eq!(asked.len(), 2);
        let field = |n: usize| (asked[n].questions["field0"].instructions.clone(), asked[n].right["field0"].clone());
        assert_eq!(field(0), ("Does the field labelled \"Street\" hold exactly \"12 River Lane\"?".into(), "yes".into()));
        assert!(field(1).1 == "no" && !field(1).0.contains("12 River Lane"), "{:?}", field(1));
        assert_eq!(asked[0].right["box1"], "yes");
        assert!(matches!(&asked[0].decision().state[..], [Part::Text(told)] if !told.contains("River")), "the picture alone is to answer");
    }

    #[test]
    fn a_pick_is_right_when_it_is_the_one_that_was_pressed() {
        assert!(picks(&[look(None), look(Some(1))], 10).is_empty(), "nothing was pressed, or a heading");
        let asked = picks(&[look(Some(4))], 10);
        let mut tally = Tally::default();
        let answer = |choice: &str| Verdicts { answers: [("pick".to_owned(), Answer { choice: Some(choice.into()), probabilities: [(choice.to_owned(), 0.8)].into(), ..Answer::default() })].into(), ..Verdicts::default() };
        tally.add(&asked[0], &answer("c4"));
        tally.add(&asked[0], &answer("c3"));
        assert!(tally.to_string().starts_with("pick   1 of 2 right (50%)"), "{tally}");
    }
}
