use super::*;

impl Agent {
    /// Says whether the page refused the click that sent it: the click went through, the look
    /// after it is on the same address, and the decision model reads on the screenshots that the
    /// form is still there with messages that answers are missing or wrong, not a confirmation
    /// or the next step. The model is told, with the fields it read as empty, and the next such
    /// click is held for one look. A recorded run sent a page again at once, twice in two
    /// minutes, and the page refused it as possible spam. The session is locked.
    pub(crate) fn note_refused_send(&self, s: &mut Session, obs: &Observation) {
        if !s.commit.done || s.commit.url != without_fragment(&obs.url) || !self.checks_on(s) {
            return;
        }
        // This send is judged once: the next plan's send is a new one.
        s.commit = CommitState::default();
        let Some(decider) = self.decider_for(s) else { return };
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_SEND_REFUSED.to_string(),
            Question::yes_no("The button that sends this form was just pressed. Does the page still show the same form, with messages that some answers are missing or wrong (text beside fields, or a list of problems), rather than a confirmation, a new step of the form with other questions, or a page that asks for something else?"),
        );
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state: page_state(obs, s.task.dom_mode(), false), questions, rule: "send_refused" });
        s.pending_calls.push(ModelCall::decision("the page refused the send", answered.as_ref(), started));
        let Ok(verdicts) = answered else { return };
        s.usage.add(verdicts.usage);
        if verdicts.yes(ASK_SEND_REFUSED).unwrap_or(0.0) < crate::review::LIKELY {
            return;
        }
        let left: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|n| n.to_string()).collect();
        let named = if left.is_empty() {
            "Read on the survey which answers the page says are missing or wrong.".to_string()
        } else {
            format!("You read these fields as empty: {}. Read on the survey which answers the page says are missing or wrong.", quoted(&left))
        };
        s.send_refused = true;
        s.notes.push(format!(
            "The page did not accept the click that sends it: it still shows the form, with messages about its answers. {named} An answer that looks chosen on the screen may not be registered by the page. Set each such field again: for a choice, open its list and click the option you want; for a box, click it, clear it and enter the value again. A message beside a field that already shows the right answer may be left from the last send: do not change that field, it clears when the page is sent again. Plan only those fields on this look. The click that sends the page is held until your next look, when you have seen the fields set."
        ));
        s.survey_again = true;
    }

    /// Judges, for each list the page draws that the browser could not read an answer from,
    /// whether its box holds one: a decision model reads the words the box shows (its label,
    /// the option or the prompt, a message about it) and answers yes or no. No class name, no
    /// word list: what is judged is what the box says. A box that reads the same as before is
    /// not asked again; with no decision model, or no answer, the field is left unsure, neither
    /// empty nor answered, so nothing is held for a guess.
    pub(crate) fn read_lists(&self, s: &mut Session, obs: &mut Observation) {
        let key = |f: &crate::observe::RequiredField| format!("{}\u{1f}{}\u{1f}{}", f.label, f.box_text, f.typed);
        let mut ask: Vec<usize> = Vec::new();
        for i in 0..obs.required.len() {
            if !obs.required[i].drawn {
                continue;
            }
            if obs.required[i].box_text.trim().is_empty() && obs.required[i].typed.trim().is_empty() {
                continue;
            }
            match s.list_reads.get(&key(&obs.required[i])) {
                Some(&answered) => obs.required[i].answered = answered,
                None => ask.push(i),
            }
        }
        if ask.is_empty() {
            return;
        }
        let decider = if self.checks_on(s) { self.decider_for(s) } else { None };
        let Some(decider) = decider else {
            for i in ask {
                obs.required[i].unsure = true;
            }
            return;
        };
        let mut questions = BTreeMap::new();
        for (n, &i) in ask.iter().enumerate() {
            let f = &obs.required[i];
            let typed = if f.typed.trim().is_empty() { String::new() } else { format!(" The text typed in its search input: {:?}.", f.typed) };
            questions.insert(
                format!("l{n}"),
                Question::yes_no(format!(
                    "A box of a web form is labelled {:?}. Everything the box shows reads: {:?}.{typed} Does the box already hold an answer that was chosen or typed in it, as opposed to showing only a prompt or placeholder that asks for one (or a message about the field)?",
                    f.label, f.box_text
                )),
            );
        }
        let state = vec![Part::Text("A person, or a helper for them, is filling in a form on a web page. For each box of the form, say whether it already holds an answer.".to_string())];
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions, rule: "lists" });
        s.pending_calls.push(ModelCall::decision(&format!("whether {} boxes of the form hold an answer", ask.len()), answered.as_ref(), started));
        let Ok(verdicts) = answered else {
            for i in ask {
                obs.required[i].unsure = true;
            }
            return;
        };
        s.usage.add(verdicts.usage);
        for (n, &i) in ask.iter().enumerate() {
            match verdicts.yes(&format!("l{n}")) {
                Some(p) => {
                    let holds = p >= 0.5;
                    obs.required[i].answered = holds;
                    s.list_reads.insert(key(&obs.required[i]), holds);
                }
                None => obs.required[i].unsure = true,
            }
        }
    }

}

/// Keeps the typing of the person's vault details to what they allow. A detail the model names
/// by key is typed by the runner, which holds the value; here the key is checked: one the vault
/// does not have, or the person keeps to themselves, is taken out of the plan; one that is
/// asked about each run holds the plan from there on until the person answers, as a click to
/// ask about does; a detail the model may read is simply typed. In auto mode the person takes no
/// part: a detail they would be asked about is typed as the others are (the model still never
/// sees its value), and one they keep to themselves stays out.
pub(super) fn hold_vault(s: &mut Session, url: &str, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    let mut at = 0;
    while at < planned.len() {
        let Kind::Type { vault: Some(key), .. } = &planned[at].kind else {
            at += 1;
            continue;
        };
        let key = key.clone();
        // A saved sign-in's password goes only to a page of its own site: the app checks the password box itself before it
        // types (an https page, a password box of that host, no frame of another site), and the model is told here when
        // the page is not the sign-in's at all.
        // A key of the Key Vault goes only to a page of its sites, and is asked about as the person chose
        // (`keys::KeyAsk`): every time, even when they handed the decisions over; once a task; or never.
        let mut every_time = false;
        let (label, policy) = if let Some((entry, part)) = s.profile.vault.key(&key).map(|(entry, part)| (entry.clone(), part)) {
            if !entry.allows(url) {
                let page = crate::vault::host_of(url);
                let sites = if entry.sites.is_empty() { "https pages".to_string() } else { entry.sites.join(", ") };
                dropped.push(format!("action {} (type): the key {:?} may be used only on {sites}", at + 1, entry.label));
                s.notes.push(format!(
                    "The harness did not type {:?}: it may be used only on {sites}, and this page is {}.",
                    entry.label,
                    if page.is_empty() { "not a page of any site".to_string() } else { page }
                ));
                planned.remove(at);
                continue;
            }
            if let Kind::Type { text, secret, .. } = &mut planned[at].kind {
                text.clear();
                *secret = true;
            }
            every_time = entry.asks() == crate::keys::KeyAsk::EveryTime;
            let policy = if entry.asks() == crate::keys::KeyAsk::Never { Policy::Fill } else { Policy::Ask };
            (format!("{} ({part})", entry.label), policy)
        } else if let Some(login) = s.profile.vault.login(&key).cloned() {
            if login.policy != Policy::Never && !login.fits(url) {
                let page = crate::vault::host_of(url);
                dropped.push(format!("action {} (type): the saved sign-in {key:?} is for {}, not this page", at + 1, login.host));
                s.notes.push(format!(
                    "The harness did not type the password of the saved sign-in {key:?}: it is for {}, and this page is {}. A saved password is typed only into a password box of its own site, on an https page.",
                    login.host,
                    if page.is_empty() { "not a page of any site".to_string() } else { page }
                ));
                planned.remove(at);
                continue;
            }
            if let Kind::Type { text, secret, .. } = &mut planned[at].kind {
                text.clear();
                *secret = true;
            }
            (format!("saved password for {}", login.host), login.policy)
        } else if let Some(field) = s.profile.vault.field(&key).cloned() {
            // A detail the model reads is typed as it would type it: there is nothing to hold back.
            if field.shown() {
                planned[at].kind = Kind::Type { text: field.value.clone(), secret: false, vault: None };
                at += 1;
                continue;
            }
            (field.label.clone(), field.policy)
        } else {
            dropped.push(format!("action {} (type): there is no vault detail {key:?}", at + 1));
            let mut keys = s.profile.vault.reference_keys().into_iter().map(str::to_string).collect::<Vec<_>>();
            keys.extend(s.profile.vault.logins.iter().filter(|login| login.policy != Policy::Never && login.fits(url)).map(|login| login.key.clone()));
            let keys = keys.join(", ");
            s.notes.push(format!("The vault has no detail with the key {key:?}. The keys you may type are: {}.", if keys.is_empty() { "none".to_string() } else { keys }));
            planned.remove(at);
            continue;
        };
        let field = crate::vault::Field { key: key.clone(), label, value: String::new(), policy, sensitive: true };
        if field.policy == Policy::Never {
            dropped.push(format!("action {} (type): the person keeps {} to themselves", at + 1, field.label));
            s.notes.push(format!("The person keeps their {} to themselves: leave the field that asks for it empty, and say so in your notes.", field.label));
            planned.remove(at);
            continue;
        }
        if field.policy == Policy::Ask && (every_time || s.task.autonomy != Autonomy::Auto) {
            match s.vault_leave.get(&key) {
                // A key asked about every time is asked again the next time.
                Some(true) if every_time => {
                    s.vault_leave.remove(&key);
                    s.vault_asked.remove(&key);
                }
                Some(true) => {}
                Some(false) => {
                    dropped.push(format!("action {} (type): the person does not allow {} to be entered", at + 1, field.label));
                    planned.remove(at);
                    continue;
                }
                None => {
                    let held = planned.split_off(at);
                    dropped.push(format!("typing {} was held back ({} with it): the person is asked first", field.label, prompt::count(held.len() - 1, "later action")));
                    if s.vault_asked.insert(key.clone()) {
                        let text = if crate::keys::parse_reference(&key).is_some() {
                            format!("May the run type your {}, kept in your Key Vault, on {}? Answer yes or no.", field.label, crate::vault::host_of(url))
                        } else {
                            format!("May the run enter your {} (kept in your vault) on this page? Answer yes or no.", field.label)
                        };
                        let question = Asked { id: format!("q{}", s.questions.len() + 1), text, vault: Some(key.clone()), ..Default::default() };
                        s.questions.push(question.clone());
                        s.asked_now.push(question);
                    }
                    s.notes.push(format!(
                        "The harness did not enter {} (vault key {key:?}): the person is asked first. Go on with everything else meanwhile; when they have answered you are told, and then plan that typing again.",
                        field.label
                    ));
                    return;
                }
            }
        }
        at += 1;
    }
}

/// The start of the key a question about attaching a file is filed under, in `Session::vault_leave`
/// and `vault_asked`, beside the keys of the vault's details: `file:<id>`.
pub(crate) const FILE_KEY: &str = "file:";

/// Keeps an upload to the files the person gave, and to the ones they allow. The model names a
/// file by its id, or none for the default; the browser attaches the file the id stands for. An
/// id the task does not have, and no id where no file is the obvious one (the one starred, or the
/// only one), are taken out of the plan before the click opens a picker that nothing could answer,
/// and the model is told which files there are: with many files, the first of a list is not a
/// choice, and a wrong file reaches a stranger. A file the person asked to be asked about holds
/// the plan from there on until they answer, as the typing of a held-back detail does; in auto
/// mode, where the person takes no part, it goes on like any other. What goes on names the file it
/// attaches.
pub(super) fn hold_upload(s: &mut Session, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    let mut at = 0;
    while at < planned.len() {
        let Kind::Upload { x, y, resource, .. } = &planned[at].kind else {
            at += 1;
            continue;
        };
        let (x, y, named) = (*x, *y, resource.trim().to_string());
        let chosen = (if named.is_empty() { s.task.default_resource() } else { s.task.resource(&named) }).cloned();
        let Some(file) = chosen else {
            if s.task.resources.is_empty() {
                dropped.push(format!("action {} (upload): the person gave no file to attach", at + 1));
                s.notes.push("The person gave no file to attach: leave the control that asks for one empty, and say so in your notes.".to_string());
            } else if named.is_empty() {
                dropped.push(format!("action {} (upload): it named no file, and none is the default", at + 1));
                s.notes.push(format!(
                    "An upload must name the file to attach, by its id: more than one could serve and none is marked default. Choose by the job the page describes and what the notes say, then plan the upload again with its \"resource\". The ids are: {}.",
                    file_ids(&s.task)
                ));
            } else {
                dropped.push(format!("action {} (upload): there is no file {named:?}", at + 1));
                s.notes.push(format!("There is no file {named:?} to attach. The ids are: {}.", file_ids(&s.task)));
            }
            planned.remove(at);
            continue;
        };
        planned[at].kind = Kind::Upload { x, y, resource: file.id.clone(), file_name: file.name.clone() };
        if file.ask && s.task.autonomy != Autonomy::Auto {
            let key = format!("{FILE_KEY}{}", file.id);
            match s.vault_leave.get(&key) {
                Some(true) => {}
                Some(false) => {
                    dropped.push(format!("action {} (upload): the person does not allow {} to be attached", at + 1, file.description));
                    planned.remove(at);
                    continue;
                }
                None => {
                    let held = planned.split_off(at);
                    dropped.push(format!("attaching {} was held back ({} with it): the person is asked first", file.description, prompt::count(held.len() - 1, "later action")));
                    if s.vault_asked.insert(key.clone()) {
                        let question = Asked {
                            id: format!("q{}", s.questions.len() + 1),
                            text: format!("May the run attach {} on this page? Answer yes or no.", file.description),
                            vault: Some(key.clone()),
                            ..Default::default()
                        };
                        s.questions.push(question.clone());
                        s.asked_now.push(question);
                    }
                    s.notes.push(format!(
                        "The harness did not attach {} (file {:?}): the person is asked first. Go on with everything else meanwhile; when they have answered you are told, and then plan that upload again.",
                        file.description, file.id
                    ));
                    return;
                }
            }
        }
        at += 1;
    }
}

/// The ids of the files the task has, for a note to a model that named another.
fn file_ids(task: &Task) -> String {
    task.resources.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join(", ")
}

pub(super) const REQUIRED_PASS_MESSAGE: &str = "Some required fields are still empty; going back to them.";
/// How many times a "done" is sent back for required fields the page shows empty. A field the
/// browser misreads as empty, or one nobody can fill, does not keep the run from ending: the
/// second time the run ends and its message says which fields were left.
pub const MAX_REQUIRED_HOLDS: u32 = 2;

/// Holds a "done" while the page shows a field it marks as required with no answer, on a page
/// the run filled something in (`Session::filled_on`). For each such field the model fills it
/// from the person's details, or, with no detail to give (or when only the person can give it: a
/// code, a file), stops with need_person and names it, so the person is asked; an optional field
/// with no detail is left alone. After `MAX_REQUIRED_HOLDS` the "done" goes through, and its
/// message says what was left: the person is told, never given "filled as far as possible". The
/// answer stays what was found. A page the run typed nothing in is no form of the run's: a search
/// typed on another page does not hold this one for its own required box. Nor is a form of the page
/// the run typed nothing in (`Session::forms_filled`): a run that narrowed a list with the boxes of
/// its filters was held twice for the required e-mail of a sign-up box at the foot of the page.
pub(super) fn hold_for_required(s: &mut Session, obs: &Observation, reply: &mut Reply) -> Option<String> {
    if reply.status != Status::Done || !s.filled_on(&obs.url) {
        return None;
    }
    let forms = s.forms_filled(obs);
    let empty: Vec<String> = obs.required.iter().filter(|field| field.empty_required() && (forms.is_empty() || forms.contains(&field.form))).map(|field| field.label.clone()).collect();
    if empty.is_empty() {
        return None;
    }
    let list = empty.iter().map(|label| format!("{label:?}")).collect::<Vec<_>>().join(", ");
    if s.required_holds >= MAX_REQUIRED_HOLDS {
        reply.message = format!("{} Required fields the page still shows empty: {list}.", reply.message.trim()).trim().to_string();
        return None;
    }
    s.required_holds += 1;
    Some(format!(
        "You reported done, but the page marks these fields as required and they hold no answer: {list}. Go to each one. Fill it from the person's details. When you have no detail for it, or only the person can give it (a code, a file, a choice that is theirs), do not invent one and do not skip it: ask for it with \"question\", with \"about\" naming it, while you go on with the rest, and when nothing else is left, stop with need_person, reason \"missing_detail\", naming those fields in \"problem\". A field the page does not mark as required, that you have no detail for, is left empty. A field that already shows its answer was read wrongly: say so in your message and report done."
    ))
}
