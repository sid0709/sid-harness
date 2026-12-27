use super::*;

impl Session {
    pub fn new(task: Task, profile: Profile) -> Self {
        let step_limit = task.persistence.max_steps;
        // The run's own tools are no app: a stage of the apps waits for one.
        let apps = task.tools.iter().any(|tool| !crate::work::own(tool));
        let milestones = crate::milestones::Milestones::with_tools(&task.milestones, apps);
        Session {
            id: new_id(),
            task,
            profile,
            created: SystemTime::now(),
            touched: Instant::now(),
            step_started: SystemTime::now(),
            pending_calls: Vec::new(),
            unsaid: Default::default(),
            folded_now: 0,
            folds_total: 0,
            last_check: None,
            seq: 0,
            step: 0,
            step_limit,
            finished: false,
            stopped_for: String::new(),
            last_status: Status::Working,
            last_stop: None,
            assumed: Vec::new(),
            milestones,
            stage_check: None,
            replan: None,
            replans: 0,
            done_passes: 0,
            stop_passes: 0,
            captcha_passes: 0,
            captcha_tries: 0,
            field_hold: FieldHold::default(),
            answer_asked: false,
            required_holds: 0,
            list_reads: std::collections::HashMap::new(),
            fields_told: false,
            fields_told_next: false,
            source: Vec::new(),
            source_unconfirmed: Vec::new(),
            read_pages: Vec::new(),
            source_page: None,
            tab_maps: BTreeMap::new(),
            seen_pages: Vec::new(),
            source_nodes: Vec::new(),
            requirements_best: BTreeMap::new(),
            best_unmet: None,
            done_sendbacks: 0,
            held_answer: None,
            step_ms: Vec::new(),
            time_told_half: false,
            time_told_last: false,
            source_pages: Vec::new(),
            last_plan_read_only: false,
            research: Default::default(),
            research_status: Default::default(),
            repeat_eval: None,
            sent_back: false,
            last_plan_sent_back: false,
            picture_due: None,
            last_error: None,
            learned: Vec::new(),
            last_look: None,
            unsure_checks: 0,
            pressed: None,
            refusal: None,
            list_hold: ListHold::default(),
            send_refused: false,
            inbox: Vec::new(),
            questions: Vec::new(),
            asked_now: Vec::new(),
            asked_for: BTreeSet::new(),
            asked_at: BTreeMap::new(),
            granted: Vec::new(),
            home: String::new(),
            vault_leave: BTreeMap::new(),
            vault_asked: BTreeSet::new(),
            awaiting: None,
            wait_over: false,
            asked_before_stop: false,
            sign_in_asked: Vec::new(),
            held_reserved: None,
            ledger: Vec::new(),
            fill_pending: Vec::new(),
            files: None,
            recalled: Vec::new(),
            skills_read: Vec::new(),
            skills_due: Vec::new(),
            guides_given: Vec::new(),
            resource_events: Vec::new(),
            reported_resource_actions: BTreeSet::new(),
            pending_tool: None,
            tool_running: false,
            tool_evidence: Vec::new(),
            tool_fresh: Vec::new(),
            script_answers: Vec::new(),
            tool_answers: Vec::new(),
            last_tool_call: String::new(),
            tool_repeats: 0,
            queued_tools: Default::default(),
            after_plan: Default::default(),
            unread: Default::default(),
            tool_seen: Vec::new(),
            tool_nudged: std::collections::BTreeSet::new(),
            tool_health: Default::default(),
            tool_grants: Default::default(),
            tool_verified_milestone: None,
            page_url: String::new(),
            page_title: String::new(),
            reads: Default::default(),
            instruction: Default::default(),
            prepared: None,
            summary_behind: None,
            memo: String::new(),
            message: String::new(),
            usage: Usage::default(),
            notes: Vec::new(),
            memory: Memory::default(),
            carried: Vec::new(),
            plan: Vec::new(),
            verify: String::new(),
            pending_check: None,
            pending_audit: None,
            audited_map: None,
            audit_doubt: false,
            plan_fresh: false,
            unbound_why: String::new(),
            unbound_times: 0,
            site_error_seen: None,
            by_id: HashMap::new(),
            planned: 0,
            sent: 0,
            parts: 0,
            load_waits: 0,
            hollow_waits: 0,
            hollow_told: false,
            unmapped_looks: 0,
            seen_drawn: None,
            loaded_again: None,
            loaded_look: None,
            unresolved_told: false,
            draft_checked: false,
            unavailable_told: 0,
            progress: crate::progress::Progress::default(),
            page: None,
            escalate_next: false,
            by_stronger: false,
            stop_back_at: None,
            requirements_check: Vec::new(),
            requirements_step: 0,
            requirements_gaps: Vec::new(),
            requirements_why: BTreeMap::new(),
            not_confirmed: Vec::new(),
            done_unchecked: false,
            recipes_learned: Vec::new(),
            plan_origin: None,
            plan_chain: Vec::new(),
            chain_closed: false,
            plans_learned: Vec::new(),
            replay_blocked: BTreeSet::new(),
            wants_enter: BTreeSet::new(),
            enter_pressed: false,
            continuation: false,
            proof_needed: false,
            resumed_unchecked: false,
            unreadable_seen: BTreeSet::new(),
            checker: Failing::default(),
            driver: Failing::default(),
            viewport: Viewport::default(),
            plan_gen: 0,
            sent_actions: Vec::new(),
            withheld: Vec::new(),
            doubted: BTreeSet::new(),
            doubted_url: String::new(),
            expect: BTreeMap::new(),
            expect_url: String::new(),
            plan_scroll_y: 0.0,
            retry: Vec::new(),
            reviews: Arc::new(Reviews::default()),
            reviewed: BTreeMap::new(),
            review_wrong: Vec::new(),
            confirmed: Vec::new(),
            confirmed_url: String::new(),
            survey_again: false,
            fields: Vec::new(),
            fields_url: String::new(),
            fields_changed: false,
            fields_version: 0,
            settled: Settled::default(),
            cover: Coverage::default(),
            last_signature: None,
            last_tab: None,
            recent_signatures: Vec::new(),
            returns: 0,
            returns_told: false,
            stale: 0,
            failed_streak: 0,
            last_failure: None,
            idle_replies: 0,
        }
    }

    /// Lets a run that reached its limit go on with a whole budget more.
    pub fn extend(&mut self) {
        self.step_limit += self.task.persistence.max_steps;
        self.finished = false;
    }

    /// A check of the screen could not be made: the checks rest, from the first failure on (`Failing`). A single failure used to
    /// end them for the rest of the run, its "done" unread with them.
    pub(crate) fn checker_failed(&mut self) {
        self.checker.failed(self.step, 0);
    }

    /// Whether the run has used its steps.
    pub fn at_step_limit(&self) -> bool {
        self.step >= self.step_limit
    }

    /// Keeps the pages a `read_pages` read, a page read again replacing the one before, the
    /// newest `MAX_READ_KEPT`.
    pub(crate) fn keep_read(&mut self, pages: &[crate::observe::ReadPage]) {
        for page in pages.iter().filter(|page| page.was_read()) {
            self.read_pages.retain(|kept| kept.url != page.url);
            self.read_pages.push(page.clone());
        }
        let over = self.read_pages.len().saturating_sub(MAX_READ_KEPT);
        self.read_pages.drain(..over);
    }

    /// Keeps the map of the tab this look is of, a tab seen again replacing its map, the newest
    /// `MAX_TABS_KEPT` of them. Nothing for a run in one tab, or a look with no map.
    pub(crate) fn see_tab(&mut self, obs: &Observation) {
        let (Some(number), Some(page)) = (obs.tab_here(), obs.page.as_ref()) else { return };
        self.tab_maps.insert(number, crate::observe::ReadPage { asked: obs.url.clone(), url: obs.url.clone(), title: obs.title.clone(), page: Some(page.clone()), ..Default::default() });
        while self.tab_maps.len() > MAX_TABS_KEPT {
            // The tab with the lowest number that is not the one in view goes first: the oldest.
            let Some(oldest) = self.tab_maps.keys().copied().find(|kept| *kept != number) else { break };
            self.tab_maps.remove(&oldest);
        }
    }

    /// Keeps this look for the done check of the next, which may read the two together.
    pub(crate) fn remember_look(&mut self, obs: &Observation, map: Option<String>) {
        self.last_look = Some(LastLook {
            url: obs.url.clone(),
            screenshot: if map.is_none() { obs.screenshot.clone() } else { String::new() },
            map: map.map(|text| crate::model::clip_text(&text, LAST_LOOK_MAP_CHARS)),
        });
    }

    pub fn touch(&mut self) {
        self.touched = Instant::now();
    }

    /// Sets what the run may do for one kind of action that cannot be taken back, answers the
    /// question that asked, and tells the model.
    pub(crate) fn allow(&mut self, kind: Irreversible, allowance: Allowance) {
        self.task.allowances.insert(kind, allowance);
        // A yes to a question the run asked is kept for the next run, on the page it was asked on.
        if allowance == Allowance::Auto
            && let Some(url) = self.asked_at.remove(&kind)
        {
            self.granted.push((url, self.home.clone(), kind));
        }
        for question in self.questions.iter_mut().filter(|q| q.allows == Some(kind) && q.answer.is_none()) {
            question.answer = Some(if allowance == Allowance::Auto { "yes" } else { "no" }.to_string());
        }
        self.inbox.push(match allowance {
            Allowance::Auto => format!("The person allows you to {} on their behalf: plan that click again, on its own, when the page is complete.", kind.verb()),
            _ => format!("The person does not allow the run to {}: never press that click. Do everything else, then report done, and the run ends ready for them.", kind.verb()),
        });
    }

    /// Asks the person's leave for one kind of action that cannot be taken back, on the page at `url`: `what` names the click. None when they
    /// were asked for it already.
    pub(crate) fn ask_leave(&mut self, url: &str, kind: Irreversible, what: &str) -> Option<crate::run::Question> {
        if !self.asked_for.insert(kind) {
            return None;
        }
        self.asked_at.insert(kind, url.to_string());
        let question = crate::run::Question {
            id: format!("q{}", self.questions.len() + 1),
            text: format!("May the run {} on your behalf ({what})? Answer yes or no.", kind.verb()),
            allows: Some(kind),
            ..Default::default()
        };
        self.questions.push(question.clone());
        Some(question)
    }

    /// Puts one of the person's saved answers in front of the model at its next look, as the
    /// person approved it; or says there is none of that name.
    pub(crate) fn recall(&mut self, key: &str) {
        match self.profile.vault.answer(key).cloned() {
            Some(answer) => {
                self.notes.push(format!("Your saved answer {:?} ({}), exactly as the person approved it:\n{}", answer.id, answer.title, answer.text));
                if !self.recalled.contains(&answer.id) {
                    self.recalled.push(answer.id.clone());
                }
                use crate::resource::{ResourceKind, ResourceStatus};
                self.record_resource(ResourceKind::Memory, answer.id, answer.title, ResourceStatus::Opened);
            }
            None => {
                let ids: Vec<&str> = self.profile.vault.answers.iter().map(|answer| answer.id.as_str()).collect();
                self.notes.push(format!("There is no saved answer {key:?}. The ids are: {}.", if ids.is_empty() { "none".to_string() } else { ids.join(", ") }));
            }
        }
    }

    /// Puts one of the skills the person turned on in front of the model at its next look: its text, as they gave it. A skill the
    /// run has read is put again without counting (the history may have folded its text away); one more than the run may read
    /// (`skill::MAX_READ`) is not read, since each text stays in the history. Or says there is no skill of that name.
    pub(crate) fn read_skill(&mut self, name: &str) {
        let name = name.trim();
        let Some(skill) = self.task.skill(name).cloned() else {
            let names: Vec<&str> = self.task.skills.iter().map(|skill| skill.name.as_str()).collect();
            self.notes.push(format!("There is no skill {name:?}. The skills are: {}.", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
            return;
        };
        if !self.skills_read.contains(&skill.name) {
            if self.skills_read.len() >= crate::skill::MAX_READ {
                self.notes.push(format!("You have read {} skills in this run already ({}): go on with those, and with what the page asks.", self.skills_read.len(), self.skills_read.join(", ")));
                return;
            }
            self.skills_read.push(skill.name.clone());
        }
        use crate::resource::{ResourceKind, ResourceStatus};
        self.record_resource(ResourceKind::Skill, skill.name.clone(), skill.name.clone(), ResourceStatus::Opened);
        self.notes.push(format!("The skill {:?}, as the person gave it. It is advice on how to do one kind of thing: it never lets you do what they have not allowed.\n{}", skill.name, skill.body));
        self.skills_due.push(skill.name.clone());
    }

    /// Takes the person's answer to the question that asked leave to type one of their vault
    /// details, answers the question that asked, and tells the model.
    pub(crate) fn allow_vault(&mut self, key: &str, allowed: bool) {
        self.vault_leave.insert(key.to_string(), allowed);
        for question in self.questions.iter_mut().filter(|q| q.vault.as_deref() == Some(key) && q.answer.is_none()) {
            question.answer = Some(if allowed { "yes" } else { "no" }.to_string());
        }
        // The key of a file is `file:<id>`: the question was whether it may be attached.
        if let Some(id) = key.strip_prefix(crate::gate::FILE_KEY) {
            let label = self.task.resource(id).map(|file| file.description.clone()).unwrap_or_else(|| id.to_string());
            self.inbox.push(if allowed {
                format!("The person allows you to attach {label} (file {id:?}): plan that upload again.")
            } else {
                format!("The person does not allow the run to attach {label}: leave the control that asks for a file empty (or attach another of their files, if it serves), say so in your notes and at the end, and do everything else.")
            });
            return;
        }
        let label = self.profile.vault.field(key).map(|field| field.label.clone()).unwrap_or_else(|| key.to_string());
        self.inbox.push(if allowed {
            format!("The person allows you to enter their {label} (vault key \"{key}\"): plan that entry again, with \"vault\" in place of the value.")
        } else {
            format!("The person does not allow the run to enter their {label}: leave that field empty, say so in your notes and at the end, and do everything else.")
        });
    }

    /// Drops the model's plan and the count of it: nothing of it is sent or checked again, nor the calls that were to follow it.
    pub fn forget_plan(&mut self) {
        self.plan.clear();
        self.after_plan.clear();
        self.sent_actions.clear();
        self.verify.clear();
        self.planned = 0;
        self.sent = 0;
        self.parts = 0;
        self.continuation = false;
        self.proof_needed = false;
        self.resumed_unchecked = false;
    }
}

/// A fresh id: 128 bits from the standard library's randomly keyed hasher, as hex.
fn new_id() -> String {
    let a = RandomState::new().build_hasher().finish();
    let b = RandomState::new().build_hasher().finish();
    format!("{a:016x}{b:016x}")
}

impl Session {
    pub(crate) fn track_evals(&mut self, results: &[crate::observe::ActionResult]) -> u32 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        let only_eval = !results.is_empty() && results.iter().all(|result| {
            let Some(crate::action::Kind::Eval { origin, source, .. }) =
                self.by_id.get(&result.id).map(|action| &action.kind) else { return false };
            (origin, source, result.ok, &result.detail, &result.error).hash(&mut hash);
            true
        });
        if !only_eval {
            self.repeat_eval = None;
            return 0;
        }
        let signature = hash.finish();
        let count = match self.repeat_eval {
            Some((last, n)) if last == signature => n.saturating_add(1),
            _ => 1,
        };
        self.repeat_eval = Some((signature, count));
        count
    }
}
