//! Stop a plan for a verification prompt when the person must handle it. In Auto mode a
//! verification skill that is turned on lets the agent solve an interactive check itself, with
//! the CAPTCHA model reading its pictures on request; a check the site is still running is waited on here.
use super::*;
use base64::Engine as _;
use crate::action::Target;
use crate::ports::ModelRequest;
use crate::skill::verification::{Check, detect};

impl Agent {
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


impl Agent {
    /// Takes the CAPTCHA readings out of a plan and asks the CAPTCHA model for each. The answers
    /// come with the next look as notes. A reading starts the plan: the picture is read from the
    /// look this plan was made on.
    pub(super) fn take_captcha_reads(&self, s: &mut Session, obs: &Observation, planned: Vec<Action>) -> (Vec<Action>, bool) {
        let mut kept = Vec::with_capacity(planned.len());
        let mut read = false;
        for action in planned {
            let Kind::Captcha { question } = &action.kind else {
                kept.push(action);
                continue;
            };
            if !kept.is_empty() {
                s.notes.push("A captcha reading must be the first action of your answer: plan what you do before it, look, and ask for the reading on the next look.".to_string());
                continue;
            }
            self.read_captcha_picture(s, obs, action.target.as_ref(), question.trim());
            read = true;
        }
        (kept, read)
    }

    /// Asks the CAPTCHA model about the picture the action names (the whole screen when none):
    /// the characters of a CAPTCHA, or a short question about what its pictures show.
    fn read_captcha_picture(&self, s: &mut Session, obs: &Observation, target: Option<&Target>, question: &str) {
        let Some(model) = self.captcha.as_ref() else {
            s.notes.push("No CAPTCHA model is set for this run: read the picture yourself with your look.".to_string());
            return;
        };
        let picture = match captcha_picture(obs, target) {
            Ok(picture) => picture,
            Err(error) => {
                s.notes.push(format!("The CAPTCHA picture could not be read: {error}. Look at the page yourself."));
                return;
            }
        };
        let asked = if question.is_empty() {
            "Read the CAPTCHA characters in the attached picture. Return only the characters, in the order they appear, with no spaces or explanation.".to_string()
        } else {
            format!("{question}\nAnswer from the attached picture. Return only the answer, in a few words.")
        };
        let messages = vec![
            Message { role: Role::System, text: "You read CAPTCHA pictures for a browser agent. Answer from the picture alone. Put only the answer in the \"text\" field of your JSON.".to_string(), ..Default::default() },
            Message { role: Role::User, text: asked, images: vec![picture], ..Default::default() },
        ];
        let schema = serde_json::json!({
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "required": ["text"],
            "additionalProperties": false,
        });
        let request = ModelRequest { messages, schema_name: "captcha".to_string(), schema };
        match model.complete(request) {
            Ok(response) => {
                s.usage.add(response.usage);
                let answer = captcha_answer(&response.content);
                if answer.is_empty() {
                    s.notes.push("The CAPTCHA model gave no reading of the picture: look at it yourself.".to_string());
                } else if question.is_empty() {
                    s.notes.push(format!("The CAPTCHA model read the CAPTCHA: {answer:?}. Type those characters into the challenge field, then submit."));
                } else {
                    s.notes.push(format!("The CAPTCHA model's answer about the picture: {answer}"));
                }
            }
            Err(error) => s.notes.push(format!("The CAPTCHA model could not read the picture: {error}. Look at it yourself.")),
        }
    }
}

/// The picture a CAPTCHA reading asks about: the target node's box of the screenshot, or the whole
/// screenshot when the action names no node. Cut from the look the plan was made on.
fn captcha_picture(obs: &Observation, target: Option<&Target>) -> Result<String, String> {
    let Some(target) = target else {
        if obs.screenshot.is_empty() {
            return Err("the look has no picture".to_string());
        }
        return Ok(obs.screenshot.clone());
    };
    let page = obs.page.as_ref().ok_or_else(|| "the look has no page map to find the picture on".to_string())?;
    let node = page.nodes.iter().find(|node| node.id == target.id).ok_or_else(|| format!("the picture [{}] is not on the page map", target.id))?;
    if node.w <= 0.0 || node.h <= 0.0 {
        return Err("the picture has no size on the page".to_string());
    }
    let raw = crate::change::decode_data_url(&obs.screenshot)?;
    let image = image::load_from_memory(&raw).map_err(|error| format!("the screenshot is not a readable image: {error}"))?;
    let (width, height) = (f64::from(image.width()), f64::from(image.height()));
    let left = node.x - obs.viewport.scroll_x;
    let top = node.y - obs.viewport.scroll_y;
    if left + node.w <= 0.0 || top + node.h <= 0.0 || left >= width || top >= height {
        return Err("the picture is not on the screen: scroll it into view first".to_string());
    }
    let x0 = left.max(0.0).min(width - 1.0).floor() as u32;
    let y0 = top.max(0.0).min(height - 1.0).floor() as u32;
    let x1 = (left + node.w).min(width).max(f64::from(x0 + 1)).ceil() as u32;
    let y1 = (top + node.h).min(height).max(f64::from(y0 + 1)).ceil() as u32;
    let crop = image.crop_imm(x0, y0, x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let mut out = Vec::new();
    crop.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|error| format!("the picture could not be cut out: {error}"))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

/// The answer text of a CAPTCHA model's reply: its `text` field when it wrote JSON, else the
/// reply itself without fences or surrounding quotes.
fn captcha_answer(content: &str) -> String {
    let trimmed = content.trim();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(text) = value.get("text").and_then(serde_json::Value::as_str)
    {
        return text.trim().to_string();
    }
    let body = trimmed.strip_prefix("```").and_then(|rest| rest.split_once('\n').map(|(_, body)| body)).unwrap_or(trimmed);
    body.strip_suffix("```").unwrap_or(body).trim().trim_matches('"').to_string()
}
