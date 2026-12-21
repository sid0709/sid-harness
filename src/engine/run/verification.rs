//! Stop a plan for a verification prompt when the person must handle it. In Auto mode a
//! verification skill that is turned on lets the agent solve an interactive check itself; a
//! check the site is still running is waited on here.
use super::*;
use crate::skill::verification::{Check, detect};

impl Agent {
    /// Whether this look shows an interactive human check that the run solves itself: Auto mode
    /// with the skill that handles it on. The step's model is the CAPTCHA model when one is chosen
    /// (`with_captcha_model`), else the driving model.
    pub(super) fn human_check_to_solve(&self, s: &Session, obs: &Observation) -> bool {
        s.task.autonomy == crate::task::Autonomy::Auto
            && detect(obs).is_some_and(|c| c.check == Check::Interactive && s.task.skill(c.skill).is_some())
    }

    pub(super) fn verification_step(&self, s: &mut Session, obs: &Observation) -> Option<Step> {
        let check = detect(obs).filter(|c| c.blocked() && s.task.skill(c.skill).is_some())?;
        // Auto mode with the matching skill on: let the model see the check and solve it
        // (tick the box, choose the pictures, type the characters). It is still told it may
        // stop for the person when the check cannot be solved.
        if check.check == Check::Interactive && s.task.autonomy == crate::task::Autonomy::Auto {
            return None;
        }
        let ko = crate::conduct::checkpoint::korean(&s.task);
        let provider = check.provider();
        let automatic = self.config.answer_waits && s.task.autonomy == crate::task::Autonomy::Auto;
        let problem = if check.generic {
            if ko { "이 페이지는 사람 인증이 필요합니다.".to_string() } else { "This page needs human verification.".to_string() }
        } else {
            match (ko, check.check) {
                (true, Check::Checking) => format!("{provider}에서 확인 중입니다."),
                (true, _) => format!("{provider}에서 사람 인증이 필요합니다."),
                (false, Check::Checking) => format!("{provider} is checking this page."),
                (false, _) => format!("{provider} needs human verification."),
            }
        };
        let action = match (ko, automatic) {
            (true, true) => {
                "이 탭에서 인증을 완료해 주세요. 확인되면 자동으로 이어갑니다. 대기가 계속되면 ‘계속’을 누르세요."
            }
            (true, false) => "이 탭에서 인증을 완료한 뒤 ‘계속’을 누르세요.",
            (false, true) => {
                "Complete any interactive check in this tab. Sid resumes when it sees the check clear. Use Continue if needed."
            }
            (false, false) => "Complete the verification in this tab, then choose Continue.",
        }.to_owned();
        let stop = StopInfo {
            reason: StopReason::Captcha,
            problem: problem.clone(),
            action,
        };
        s.forget_plan();
        let waiting = Awaiting {
            question: String::new(),
            stop: stop.clone(),
            message: problem.clone(),
            answer: None,
            hand: true,
            url: observe::without_fragment(&obs.url).into(),
            base: None,
            last: None,
            asked: 0,
            asked_at: None,
        };
        self.log_event(s, "verification", serde_json::json!({
            "provider": check.skill, "managed": check.check == Check::Checking, "auto": automatic,
        }));
        if !self.config.answer_waits {
            return Some(self.end_waiting(s, obs, waiting));
        }
        s.awaiting = Some(waiting);
        s.wait_over = false;
        s.message = problem.clone();
        let step = Step {
            status: Status::Working,
            hand: Some(stop),
            message: problem,
            number: s.step,
            usage: s.usage,
            ..Default::default()
        };
        Some(self.step_without_model(s, obs, s.stale, step, trace::SOURCE_ANSWER))
    }
}
