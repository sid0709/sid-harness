use super::*;

pub(super) struct AnsweredLook {
    pub(super) sig: change::Signature,
    pub(super) stale: u32,
    pub(super) failure: Option<FailedAttempt>,
    pub(super) streak: u32,
    pub(super) number: u32,
    pub(super) checks: bool,
    pub(super) hybrid: bool,
    pub(super) images: Vec<String>,
    pub(super) kept_view: String,
    pub(super) person: Vec<String>,
    pub(super) replay_origin: Option<plans::PlanOrigin>,
    pub(super) replay_origin_used: bool,
    pub(super) answer: recover::Answer,
    pub(super) calls: Vec<ModelCall>,
    pub(super) observed_map: Option<String>,
    /// The map of the page this step was sent, whole: none when it stood in the history.
    pub(super) map: Option<memory::SentMap>,
    /// The parts of the instruction this step was given (`guides`).
    pub(super) guides: Vec<crate::history::kept::KeptSkill>,
}

impl Agent {
    pub(super) fn apply_model_reply(&self, s: &mut Session, obs: &Observation, step: AnsweredLook) -> Step {
        let AnsweredLook {
            sig, stale, failure, streak, number, checks, hybrid, images, kept_view,
            person, replay_origin, replay_origin_used, answer, calls, observed_map, mut map, guides,
        } = step;
        let content = answer.content;
        let mut reply = answer.reply;
        s.unsaid.add(model::secrets(&mut reply.actions, obs.page.as_ref()));
        super::misfiled::take_misfiled_actions(&mut reply, &s.task.tools);
        // A key's tool types its value on the page: its call is the click and the typing it comes to.
        let mut key_notes = Vec::new();
        super::keyed::take_key_calls(&mut reply, &s.profile.vault.keys, &mut key_notes);
        // A step that is no plan leaves no plan to follow.
        s.plan_origin = None;

        // Only a step the model answered counts: a retry of a failed call sends the same screen.
        s.step = number;
        // A remembered answer is attributable after the model has been given its text.
        if !replay_origin_used {
            s.record_memory_uses(reply.memory_uses.take().unwrap_or_default());
        }
        if !replay_origin_used && !s.task.conversation.trim().is_empty()
            && !s.resource_events.iter().any(|event| event.kind == crate::resource::ResourceKind::Memory && event.id == "conversation")
        {
            use crate::resource::{ResourceKind, ResourceStatus};
            s.record_resource(ResourceKind::Memory, "conversation".into(), "Earlier conversation".into(), ResourceStatus::Opened);
        }
        s.stale = stale;
        s.recent_signatures.push(sig.clone());
        if s.recent_signatures.len() > progress::RECENT_SCREENS {
            s.recent_signatures.remove(0);
        }
        s.last_signature = Some(sig);
        s.failed_streak = streak;
        s.last_failure = failure;
        s.carried.clear();
        // The skills this look put in front of the model go with its turn; one read from here on goes with the next.
        let shown_skills = std::mem::take(&mut s.skills_due);
        s.guides_given.extend(guides.iter().map(|guide| guide.name.clone()));
        s.notes.clear();
        s.notes.extend(key_notes);
        s.inbox.clear();
        let earlier_memo = s.memo.clone();
        if let Some(memo) = reply.memo.take() {
            s.memo = model::noted(&s.memo, &memo);
        }
        // What the model says it saw is put to the decision model against the page's text, and against what the connected tools returned at
        // this look, while the plan runs (`ask::start_audit`).
        let returned = std::mem::take(&mut s.tool_fresh);
        if reply.status == Status::Working {
            self.start_audit(s, obs, &reply, &earlier_memo, &returned);
        }
        s.note_fields(&reply, obs);
        // What the model assumed is kept as it comes, and once the run ends the lines that answer the same question are merged.
        if reply.assumed.is_some() || reply.status != Status::Working {
            let lines = reply.assumed.clone().unwrap_or_default();
            self.note_assumed(s, &lines, reply.status != Status::Working);
        }
        // What became of the milestone in progress: the list moves on, and the next look shows it. A stage said done is
        // checked on the page meanwhile, on a thread of its own; a stage that failed has the plan made again the same way.
        if let Some(report) = reply.milestone.take() {
            self.update_milestone(s, obs, &report, reply.status);
        }
        // A question for the person is kept, and sent with the step; the run goes on. One the
        // run already asked, in the same words or in others that mean it, is not asked again; nor
        // is a detail asked for before under the same name. A question for a detail keeps the page
        // it was asked on, which the run does not leave before the answer comes (`gate::hold_for_answer`).
        let mut questions: Vec<Question> = Vec::new();
        if let Some(asking) = reply.question.take() {
            let text = asking.text.trim().to_string();
            let about = model::clip_text(asking.about.as_deref().unwrap_or("").trim(), MAX_ABOUT_CHARS);
            if s.task.autonomy == Autonomy::Auto {
                // The person takes no part in auto mode and is not asked: the question is dropped, and the model is told, with its
                // next look, to leave the field and go on (ACN-44; the run asked in auto mode too before 2026-11-06).
                if !text.is_empty() {
                    s.notes.push(NO_QUESTION_IN_AUTO.to_string());
                }
            } else if !text.is_empty() && !self.asked_before(s, &text, &about) {
                // A detail's answers are the page's list, which may be long; a choice's are the run's own few.
                let most = if about.is_empty() { super::MAX_CHOICES } else { MAX_QUESTION_OPTIONS };
                let mut question = Question {
                    id: format!("q{}", s.questions.len() + 1),
                    text: model::clip_text(&text, MAX_MESSAGE_CHARS),
                    options: super::offered(asking.options.unwrap_or_default(), most, !about.is_empty()),
                    why: model::clip_text(asking.why.as_deref().unwrap_or("").trim(), super::MAX_WHY),
                    private: asking.private == Some(true) && !about.is_empty(),
                    page: if about.is_empty() { String::new() } else { observe::without_fragment(&obs.url).to_string() },
                    about,
                    ..Default::default()
                };
                self.judge_secret(s, &mut question, obs);
                questions.push(question);
            }
        }
        s.questions.extend(questions.iter().cloned());

        let screens: Vec<f64> = obs.survey.iter().map(|screen| screen.scroll_y).collect();
        let written = reply.actions.len();
        let capabilities = s.task.browser;
        let mut unavailable = Vec::new();
        reply.actions.retain(|action| {
            let enabled = match action.kind.as_str() {
                "read_pages" => capabilities.read_pages && (s.task.dom_mode() || capabilities.session),
                "read_document" => capabilities.read_document,
                "paste" => capabilities.paste && s.task.dom_mode(),
                "fill" => s.task.dom_mode(),
                "forward" | "reload" | "stop" | "find" => capabilities.chrome,
                "eval" => capabilities.session,
                "capture" | "download" => capabilities.files,
                _ => true,
            };
            if !enabled {
                unavailable.push(format!("{} is unavailable in this browser mode", action.kind));
                return false;
            }
            // A connected tool that reaches a site is the way in to it. The first time the run goes to a page of such a site, the
            // step is held back and the run is told so, with the tools' names: the request may lay out a way through the site's
            // pages, and the way through them is the slow one. Asked for again, the page is gone to: some things only a page does.
            let urls: Vec<&str> = match action.kind.as_str() {
                "navigate" | "new_tab" => action.url.as_deref().into_iter().collect(),
                "read_pages" => action.urls.iter().flatten().map(String::as_str).collect(),
                _ => Vec::new(),
            };
            if let Some((site, titles)) = crate::tools::reaching(&s.task.tools, &urls)
                && s.tool_nudged.insert(site.clone())
            {
                unavailable.push(format!("{} held back: connected tools reach {site}", action.kind));
                // The model is told at its next look, which is where the notes go.
                s.notes.push(format!(
                    "Your {} step was not made: connected tools reach {site} ({}) and give what its pages give, with no page opened. Use them to find, read and write there; ask for the page again only for what they cannot do.",
                    action.kind,
                    titles.join(", ")
                ));
                return false;
            }
            true
        });
        // Which control a label names, when it does not fit the number beside it, is the decision model's to say (`ask.rs`).
        let resolver: Box<dyn model::LabelResolver> = match self.decider_for(s) {
            Some(decider) if self.checks_on(s) => Box::new(crate::ask::LabelAsker::new(decider)),
            _ => Box::new(model::NoResolver),
        };
        s.name_files(&mut reply.actions);
        let (planned, mut dropped) = model::check_actions(number, std::mem::take(&mut reply.actions), &obs.viewport, self.config.plan_limit(checks), &screens, obs.page.as_ref(), resolver.as_ref());
        // A plan that named a control wrongly read the page wrongly: the next look has it whole.
        if !dropped.is_empty() {
            map = None;
            s.memory.let_go();
        }
        // What of the plan cannot go out as written is told to the model at its next look, with why. Only the trace was told before,
        // and a run went on counting on a key action of thirteen keys that never went out (2026-12-10). A step held back for a
        // connected tool has a note of its own.
        if reply.status == Status::Working {
            let unsent: Vec<&str> = dropped.iter().chain(unavailable.iter().filter(|why| !why.contains(" held back: "))).map(String::as_str).collect();
            if !unsent.is_empty() {
                s.notes.push(unsent_note(&unsent));
            }
        }
        let nudged = unavailable.iter().filter(|why| why.contains(" held back: ")).count();
        dropped.extend(unavailable);
        // How many actions of the plan could not be carried out, an entry of a fill for each it holds: the click that sends the
        // page waits for them. A survey or a resume is a request the harness grants, not an action lost.
        let mut lost = dropped.len();
        let (mut planned, survey_asked) = without_survey(planned);
        // A saved answer the model asks to read comes with its next look.
        let (kept, recalls) = without_recall(planned);
        planned = kept;
        let recalled = reply.status == Status::Working && !recalls.is_empty();
        if reply.status == Status::Working {
            for key in &recalls {
                s.recall(key);
            }
        }
        // A skill the model asks to read comes with its next look, as a saved answer does.
        let (kept, skill_reads) = without_skill(planned);
        planned = kept;
        let skill_read = reply.status == Status::Working && !skill_reads.is_empty();
        if reply.status == Status::Working {
            for name in &skill_reads {
                s.read_skill(name);
            }
        }
        // A CAPTCHA picture the model asks the CAPTCHA model to read comes with its next look.
        let (kept, captcha_read) = if reply.status == Status::Working {
            self.take_captcha_reads(s, obs, planned)
        } else {
            (planned, false)
        };
        planned = kept;
        // A plan kept at an unsure check goes on where it stopped when the model says resume.
        let (kept, resume) = without_resume(planned);
        planned = kept;
        let resume = resume && reply.status == Status::Working && planned.is_empty() && !s.plan.is_empty();
        if !resume {
            s.plan.clear();
        }
        // A run that did not turn surveys on is not told they exist; one the model asks for anyway is ignored.
        let survey_asked = survey_asked && s.task.survey;
        action::inherit_zones(&mut planned);
        // What earlier runs learned of the kind of control a pick is made in goes with the pick.
        if let Some(page) = obs.page.as_ref() {
            crate::recipes::hint_choices(&mut planned, page, &crate::recipes::site_of(&obs.url), &s.task.recipes);
        }
        // Typing into a control the map cannot read is checked on the screen, whether or not the
        // model wrote a check for it.
        if s.task.hybrid()
            && !obs.screenshot.is_empty()
            && let Some(page) = obs.page.as_ref()
        {
            model::check_typing_into_unreadable(&mut planned, page);
        }
        let (kept, blue) = s.without_blue_scrolls(planned, obs);
        planned = kept;
        if blue > 0 {
            lost += blue;
            dropped.push(format!("{} to a settled part of the page not made", prompt::count(blue, "scroll")));
            s.notes.push(map::BLUE_SCROLL_NOTE.to_string());
        }
        // Each labelled point of a plan made from a survey is checked against its label before
        // the plan runs; a doubt is told to the model, never acted on.
        if reply.status == Status::Working {
            self.check_plan_points(s, &planned, obs);
        }
        // The gate: the one place the harness may stop, change, or question the plan.
        self.gate(s, obs, &mut reply, &mut planned, &mut dropped, number, lost);
        // An eval may change things on its site only as far as the person allowed it there.
        s.mark_session_writes(&mut planned);
        // A plan that commits something (sends, pays, posts...) waits for the check of the milestone the model just said was
        // done, at most 1.5 s: one the page does not show done sends the plan back, and the model looks again.
        if reply.status == Status::Working
            && planned.iter().any(|action| action.commit.irreversible().is_some())
            && let Some(note) = self.settle_stage(s, crate::milestones::STAGE_COMMIT_WAIT, true)
        {
            dropped.push(format!("{} held: it commits, and the milestone said done before it is not shown done", prompt::count(planned.len(), "action")));
            planned = vec![Action::new(format!("s{number}a1"), Kind::Wait { ms: 300 })];
            s.notes.push(note);
            s.sent_back = true;
        }
        s.message = reply.message.trim().to_string();
        s.note_fills_planned(&planned);
        // What this plan fills in, by zone, for the reviews of its zones.
        s.plan_gen += 1;
        s.expect = BTreeMap::new();
        s.expect_url = observe::without_fragment(&obs.url).to_string();
        s.progress.on(format!("{} {}", obs.tab_here().unwrap_or_default(), s.expect_url));
        s.plan_scroll_y = obs.viewport.scroll_y;
        if let Some(settled) = &reply.settled {
            s.mark_settled(obs, settled, &planned);
        }
        s.set_fence(&planned, obs);
        // The line that stands for the step once it is folded names the whole plan, not only
        // the batch that goes out first.
        let summary = memory::summary_line(number, &s.message, &planned);

        // Whether the answer asked for a connected tool, made or not: an answer whose call was refused did not ask for nothing.
        let asked_tool = reply.tool.is_some() || reply.tools.as_ref().is_some_and(|tools| !tools.is_empty());
        let mut waiting_for_tool = false;
        if reply.status == Status::Working && s.awaiting.is_none() {
            // Calls asked for together are made one after another: the first now, the rest before the next look (`Agent::step`). Actions
            // beside them go out first, and the calls follow if all of them went well (`tools::after_plan`).
            let choices = reply.tool.take().into_iter().chain(reply.tools.take().unwrap_or_default()).take(crate::tools::MAX_TOOL_CALLS).collect();
            // A page not gone to because a tool reaches its site, and a scroll with nothing to bring, are no loss to the plan.
            let whole = dropped.len() == nudged + usize::from(blue > 0) && !s.sent_back;
            if !whole || resume || !planned.is_empty() || !questions.is_empty() {
                s.after_plan = choices;
                if !whole {
                    s.drop_calls(crate::tools::NOT_WHOLE);
                }
            } else {
                s.queued_tools = choices;
                if let Some(question) = s.next_queued() {
                    questions.push(question);
                    waiting_for_tool = true;
                }
            }
        }
        if !waiting_for_tool && s.after_plan.is_empty() {
            // A step that is not a tool call ends the run of the same call asked for again.
            s.last_tool_call.clear();
            s.tool_repeats = 0;
        }
        let mut idle = false;
        let (actions, mut dropped) = if waiting_for_tool {
            s.forget_plan();
            (Vec::new(), dropped)
        } else if reply.status != Status::Working {
            // A run that ends may still scroll what the person must act on into view; and,
            // with none planned, brings the first line the answer was read from onto the
            // screen for them, which costs no call.
            s.forget_plan();
            let mut scrolls = scroll_only(planned, MAX_STOP_SCROLLS);
            let read_elsewhere = s.source_page.clone().filter(|url| observe::without_fragment(url) != observe::without_fragment(&obs.url));
            if scrolls.is_empty()
                && let Some(url) = read_elsewhere
            {
                // A multi-tab run ends in the tab where it finished the work. Show the source on
                // screen when requested, or when the browser works in a single tab as before.
                if !s.task.tabs || s.task.show_screen {
                    let tab = obs.tabs.iter().find(|tab| tab.state != observe::TabState::Here && observe::without_fragment(&tab.url) == observe::without_fragment(&url)).map(|tab| tab.number);
                    let kind = tab.map_or(Kind::Navigate { url }, |tab| Kind::SwitchTab { tab });
                    scrolls.push(Action::new(format!("s{number}a1"), kind));
                }
            } else if scrolls.is_empty() {
                // Each region of the page the answer was read from is brought into view in turn, up to `MAX_CLOSING_FRAMES`, and the
                // runner keeps a picture of each (`closing-N.jpg`).
                for (at, kind) in source_scrolls(s, obs).into_iter().enumerate() {
                    scrolls.push(Action::new(format!("s{number}a{}", at + 1), kind));
                }
            }
            (scrolls, dropped)
        } else if let Some(hand) = s.awaiting.as_ref().map(|waiting| waiting.hand) {
            // The run waits for the person (`gate::hold_for_answer`, `gate::hold_for_hand`): nothing goes out meanwhile
            // but, for their hand, the scrolls that bring what they must act on into view; the plan is made again once
            // the wait is over.
            s.forget_plan();
            (if hand { scroll_only(planned, MAX_STOP_SCROLLS) } else { Vec::new() }, dropped)
        } else if resume {
            let plan = std::mem::take(&mut s.plan);
            self.send_batch(s, plan, dropped)
        } else {
            if planned.is_empty() && !survey_asked && !recalled && !skill_read && !captcha_read {
                // A working run with nothing valid to do waits and looks again, and is told so (`idle_note`).
                idle = s.after_plan.is_empty();
                if idle {
                    dropped.push("no usable action; waiting before the next look".to_string());
                }
                planned.push(Action::new(format!("s{number}a1"), Kind::Wait { ms: 200 }));
            }
            // Where this plan came from: kept when it carries the page on, and counted against when a kept one does not hold.
            let site = crate::recipes::site_of(&obs.url);
            self.start_plan_chain(s, obs.page.as_ref());
            s.plan_origin = match replay_origin {
                Some(origin) => Some(origin),
                None if self.config.replay => obs.page.as_ref().and_then(|page| plans::origin_of(&site, &plans::page_key(page), &s.unsaid.out_of(&content), page, &s.profile, &s.task.resources)),
                None => None,
            };
            self.take_plan(s, planned, dropped)
        };
        // Answers in a row that keep the run working with nothing to do are counted, and the model hears of each at its next look.
        s.idle_replies = if idle { s.idle_replies + 1 } else { 0 };
        if idle {
            s.notes.push(idle_note(s.idle_replies, written > 0, asked_tool, &format!("s{number}a1")));
        }

        let skills = shown_skills.iter().filter_map(|name| s.task.skill(name)).map(|skill| crate::history::kept::KeptSkill { name: skill.name.clone(), text: skill.body.clone() }).collect();
        let remembered = crate::history::kept::without_repeated_data(content, &s.memo, &actions);
        s.memory.record(Turn { number, text: kept_view, images, map, returned, answer: remembered, summary, person, read: crate::history::kept::of(&obs.pages_read), skills, guides });
        s.memory.release_images(self.config.keep_images);
        s.instruction.answered();

        // The gate may have asked the person for leave: that question goes with the step too.
        let mut questions = questions;
        questions.extend(s.asked_now.drain(..));
        // What the harness held back since the model last looked, so the trace shows it.
        let mut withheld = std::mem::take(&mut s.withheld);
        withheld.append(&mut dropped);
        let dropped = withheld;
        let survey = reply.status == Status::Working && self.survey_next(s, survey_asked);
        // A step that calls a tool does nothing to the page, and is no stall: the answer it brings is the progress. The same call
        // asked for again and again is what ends such a run (`tool_repeats`, `run::look`).
        s.last_plan_read_only = waiting_for_tool || (actions.is_empty() && (skill_read || recalled || captcha_read))
            || (!actions.is_empty() && actions.iter().all(|a| a.kind.screen_independent()));
        // Background scripts can mutate remote state without changing the visible page.
        if !actions.is_empty() && (!s.last_plan_read_only || actions.iter().any(|a| matches!(a.kind, Kind::Eval { .. }))) {
            s.tool_seen.clear();
            s.last_tool_call.clear();
            s.tool_repeats = 0;
        }
        s.last_plan_sent_back = std::mem::take(&mut s.sent_back);
        if reply.status != Status::Working
            && let Some(learned) = &reply.learned
        {
            s.learned = learned.iter().map(|line| line.trim()).filter(|line| !line.is_empty()).take(MAX_LEARNED).map(|line| model::clip_text(line, MAX_LEARNED_CHARS)).collect();
        }
        if hybrid && actions.iter().any(|a| matches!(a.kind, Kind::Drag { .. })) {
            s.picture_due = Some("a drag was made, which the map cannot show the effect of".to_string());
        }
        // A "done" the gate let through is the last browser stage's "done when" met.
        if reply.status == Status::Done {
            s.milestones.finish_done();
        }
        let step = Step {
            status: reply.status,
            message: s.message.clone(),
            answer: if reply.status == Status::Working { None } else { reply.answer.as_deref().map(lookup::tidy).filter(|a| !a.is_empty()) },
            stop: if reply.status == Status::Working { None } else { reply.stop.clone() },
            actions,
            number,
            resource_events: Vec::new(),
            waiting_for_tool,
            usage: s.usage,
            dropped,
            survey,
            survey_focus: Vec::new(),
            fields: Vec::new(),
            settled: None,
            questions,
            awaiting: s.awaiting.as_ref().filter(|waiting| !waiting.hand).map(|waiting| waiting.question.clone()),
            hand: s.awaiting.as_ref().filter(|waiting| waiting.hand).map(|waiting| waiting.stop.clone()),
            milestones: (!s.milestones.is_empty()).then(|| s.milestones.clone()),
            report: None,
        };
        if step.status != Status::Working {
            s.finished = true;
            s.stopped_for = step.message.clone();
        }
        let mut entry = entry_for(s, obs, stale);
        entry.step = number;
        if replay_origin_used {
            entry.source = trace::SOURCE_REPLAY.to_string();
        }
        entry.observation = reply.observation.clone();
        entry.memo = s.memo.clone();
        entry.status = step.status;
        entry.message = step.message.clone();
        entry.answer = step.answer.clone();
        entry.stop = step.stop.clone();
        entry.dropped = step.dropped.clone();
        entry.check = s.last_check.take();
        entry.usage = s.usage;
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &step.actions, calls);
        s.remember_look(obs, observed_map);
        step
    }

}

/// The note on what of the last plan did not go out, each with why.
fn unsent_note(unsent: &[&str]) -> String {
    format!("Not sent from your last plan, so not done: {}.", unsent.join("; "))
}

/// What the model is told at the look after an answer that kept the run working with nothing to do: the harness only waited and
/// looked again. Told nothing, and shown that wait as done, a run answered so seventeen times in a row while its notes named the
/// next step (2026-12-10).
fn idle_note(times: u32, planned_some: bool, asked_tool: bool, wait: &str) -> String {
    let opening = if times > 1 {
        format!("Your last {times} answers in a row kept the run working with nothing done: each time")
    } else {
        "Your last answer kept the run working, but".to_string()
    };
    let why = if asked_tool {
        "its tool call was not made (a note here says why)"
    } else if planned_some {
        "none of the actions it planned could be sent (the notes here say why)"
    } else {
        "it planned no action and called no tool"
    };
    format!("{opening} {why}, so the harness only waited ({wait}) and looked again. An answer with no action does nothing: plan now the actions that take the next step your notes name, call the tool it needs, or report done or stuck.")
}
