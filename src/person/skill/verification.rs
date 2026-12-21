//! Only use the visible page map. A provider badge, script, footer, or
//! background frame is not evidence that a visitor has to do anything.
use super::{CAPTCHA, HCAPTCHA, TURNSTILE};
use crate::observe::Observation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Checking,
    Interactive,
    Passed,
}

/// Whether this skill name is one of the human-check handlers.
pub(crate) fn handles(name: &str) -> bool {
    matches!(name, CAPTCHA | HCAPTCHA | TURNSTILE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Verification {
    pub skill: &'static str,
    pub check: Check,
}

impl Verification {
    pub fn provider(&self) -> &'static str {
        match self.skill {
            HCAPTCHA => "hCaptcha",
            TURNSTILE => "Cloudflare",
            _ => "reCAPTCHA",
        }
    }

    pub fn blocked(&self) -> bool {
        self.check != Check::Passed
    }
}

pub(crate) fn detect(obs: &Observation) -> Option<Verification> {
    let map = obs.page.as_ref()?;
    let mut hcaptcha = false;
    let mut recaptcha = false;
    let mut cloudflare = false;
    let mut waiting = false;
    let mut verify = false;
    let mut passed = false;
    let mut input = None;
    for n in &map.nodes {
        if n.w <= 0.0 || n.h <= 0.0 || n.states.iter().any(|s| s == "hidden") {
            continue;
        }
        let name = n.name.trim().to_lowercase();
        let frame = n.role == "frame";
        hcaptcha |= name == "hcaptcha" || (frame && name.contains("hcaptcha"));
        recaptcha |= name == "recaptcha" || (frame && name.contains("recaptcha"));
        cloudflare |= name == "cloudflare"
            || name == "powered by cloudflare"
            || name.starts_with("performance & security by cloudflare")
            || (frame && (name.contains("cloudflare") || name.contains("turnstile")));
        let label = name.trim_end_matches(['.', '…', '!']);
        let human = matches!(
            label,
            "i am human"
                | "i'm human"
                | "verify you are human"
                | "verify you are a human"
                | "사람입니다"
                | "사람인지 확인"
                | "사람인지 확인하세요"
                | "사람임을 확인합니다"
        );
        let robot = matches!(
            label,
            "i'm not a robot" | "i am not a robot" | "로봇이 아닙니다"
        );
        if n.role == "checkbox" && (human || robot) {
            let checked = n.states.iter().any(|s| s == "checked");
            // One completed widget must not mask another pending one.
            if !checked || input.is_none() {
                input = Some((checked, robot));
            }
        }
        if matches!(
            n.role.as_str(),
            "text" | "heading" | "button" | "checkbox" | "label"
        ) {
            verify |= human;
            waiting |= label.starts_with("verifying you are human")
                || label.starts_with("checking your browser")
                || label == "performing security verification"
                || label.starts_with("사람인지 확인하는 중");
            passed |= matches!(
                label,
                "verification successful" | "verification complete" | "인증 성공" | "확인 완료"
            );
        }
    }
    let interstitial = matches!(
        obs.title.trim().to_lowercase().trim_end_matches(['.', '…']),
        "just a moment" | "잠시만 기다려 주세요"
    );
    let (skill, check) = if let Some((checked, robot)) = input {
        let skill = if hcaptcha {
            HCAPTCHA
        } else if cloudflare {
            TURNSTILE
        } else if recaptcha || robot {
            CAPTCHA
        } else {
            HCAPTCHA
        };
        (
            skill,
            if checked {
                Check::Passed
            } else {
                Check::Interactive
            },
        )
    } else if (hcaptcha || recaptcha) && waiting && !verify && !passed && !cloudflare {
        // An explicitly running, managed verification can finish on its own.
        // A provider badge alone is still not a reason to pause the plan.
        (if hcaptcha { HCAPTCHA } else { CAPTCHA }, Check::Checking)
    } else if hcaptcha && (verify || passed) {
        (
            HCAPTCHA,
            if passed {
                Check::Passed
            } else {
                Check::Interactive
            },
        )
    } else if (cloudflare || interstitial) && (verify || waiting) {
        (
            TURNSTILE,
            if verify {
                Check::Interactive
            } else {
                Check::Checking
            },
        )
    } else if cloudflare && passed {
        (TURNSTILE, Check::Passed)
    } else {
        return None;
    };
    Some(Verification { skill, check })
}
