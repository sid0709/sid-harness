//! A skill found no login for its site (`skillset::sign_in`): the run asks the person to sign in rather than opening the
//! site's pages to check, which signs no one in. With someone there, the sign-in page the skill declares opens in a tab of
//! its own and the run waits on it for their hand, as for any sign-in (`gate::hold_for_hand`), then goes on in the same
//! session once the page moved on or they wrote; with no one there, the run ends asking for it. Each skill is asked once
//! in a run: one still signed out after that is the model's to report.

use super::*;
use crate::skillset::SiteSkill;

impl Agent {
    /// The step that asks the person to sign in to the site of `skill`, or none when they were asked already in this run
    /// (the model is told so instead).
    pub(super) fn ask_sign_in(&self, s: &mut Session, obs: &Observation, skill: &'static SiteSkill) -> Option<Step> {
        let title = crate::skill::title(skill.name);
        if s.sign_in_asked.contains(&skill.name) {
            s.notes.push(format!(
                "The {title} skill still finds no login after the person was asked to sign in. Do not open the site's pages to check: say in your answer that Sid has no {title} login, and finish what the rest of the task needs."
            ));
            return None;
        }
        s.sign_in_asked.push(skill.name);
        let problem = format!("Sid has no {title} login, and the {title} skill reads with the person's own.");
        if !self.config.answer_waits || skill.sign_in.is_empty() {
            let where_to = if skill.sign_in.is_empty() { String::new() } else { format!(" ({})", skill.sign_in) };
            let stop = StopInfo { reason: StopReason::Credentials, problem: problem.clone(), action: format!("Sign in to {title} in Sid{where_to}, then ask again.") };
            return Some(self.end_run(s, obs, 0, Status::NeedPerson, problem, stop));
        }
        let stop = StopInfo {
            reason: StopReason::Credentials,
            problem: problem.clone(),
            action: format!("Sign in to {title} in the tab Sid opened; the run goes on once you have."),
        };
        s.drop_calls(crate::tools::NOT_WHOLE);
        s.forget_plan();
        let url = skill.sign_in.to_string();
        let kind = if s.task.tabs { Kind::NewTab { url, background: false } } else { Kind::Navigate { url } };
        // The wait takes the page it opened at its first look (`hand_done`): a sign-in page may move on to its own address.
        s.awaiting = Some(Awaiting {
            question: String::new(),
            stop: stop.clone(),
            message: problem,
            answer: None,
            hand: true,
            url: String::new(),
            base: None,
            last: None,
            asked: 0,
            asked_at: None,
        });
        s.wait_over = false;
        let message = format!("Waiting for you: {}", stop.action);
        s.message = message.clone();
        let step = Step {
            status: Status::Working,
            message,
            number: s.step,
            usage: s.usage,
            hand: Some(stop),
            actions: vec![Action::new(format!("s{}a0", s.step), kind)],
            ..Default::default()
        };
        Some(self.step_without_model(s, obs, s.stale, step, trace::SOURCE_ANSWER))
    }
}
