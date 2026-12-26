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
    /// A page's own challenge (a picture and a box for the characters), with no provider's widget.
    pub generic: bool,
}

impl Verification {
    pub fn provider(&self) -> &'static str {
        if self.generic {
            return "Human verification";
        }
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
    let mut hcaptcha_frame = false;
    let mut recaptcha_frame = false;
    let mut cloudflare_frame = false;
    let mut waiting = false;
    let mut verify = false;
    let mut passed = false;
    let mut input = None;
    // A provider's picture challenge opened inside its frame, and a page's own image challenge.
    let mut challenge = false;
    let mut image_hint = false;
    let mut field_hint = false;
    // Whether the nodes that come are in a provider's frame: its name is the same in every language.
    let mut within = false;
    // What Cloudflare's page before a site shows in every language: the site's own address for a
    // heading, and the number of the visit.
    let host = crate::vault::host_of(&obs.url);
    let mut titled = false;
    let mut numbered = false;
    for n in &map.nodes {
        within &= n.frame > 0;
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
        hcaptcha_frame |= frame && name.contains("hcaptcha");
        recaptcha_frame |= frame && name.contains("recaptcha");
        cloudflare_frame |= frame && (name.contains("cloudflare") || name.contains("turnstile"));
        if frame {
            within = ["hcaptcha", "recaptcha", "cloudflare", "turnstile"].iter().any(|provider| name.contains(provider));
        }
        titled |= n.role == "heading" && !host.is_empty() && name == host;
        numbered |= name.starts_with("ray id");
        // An instruction inside a frame that asks for pictures is a challenge to solve. A
        // provider's badge or notice on the page itself does not count.
        if n.frame > 0 && challenge_instruction(&name) {
            challenge = true;
        }
        if n.role == "img" && image_challenge(&name) {
            image_hint = true;
        }
        if matches!(n.role.as_str(), "textbox" | "text" | "label" | "heading") && character_field(&name) {
            field_hint = true;
        }
        let label = name.trim_end_matches(['.', '…', '!']);
        let human = matches!(
            label,
            "i am human"
                | "i'm human"
                | "verify you are human"
                | "verify you are a human"
        );
        let robot = matches!(label, "i'm not a robot" | "i am not a robot");
        // A provider's frame has one box to tick, whatever it says.
        if n.role == "checkbox" && (human || robot || within) {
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
                || label == "performing security verification";
            passed |= matches!(label, "verification successful" | "verification complete");
        }
    }
    let before_the_site = titled && numbered;
    waiting |= before_the_site;
    let interstitial = before_the_site
        || obs.title.trim().to_lowercase().trim_end_matches(['.', '…']) == "just a moment";
    // A provider's picture challenge that has opened: a checkbox already ticked or gone is
    // still a check to solve while the pictures and their instruction are there.
    if challenge && (hcaptcha_frame || recaptcha_frame || cloudflare_frame) {
        let skill = if hcaptcha_frame {
            HCAPTCHA
        } else if cloudflare_frame {
            TURNSTILE
        } else {
            CAPTCHA
        };
        return Some(Verification { skill, check: Check::Interactive, generic: false });
    }
    // A page's own picture and box for the characters, with no provider's widget.
    if image_hint && field_hint {
        return Some(Verification { skill: CAPTCHA, check: Check::Interactive, generic: true });
    }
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
    Some(Verification { skill, check, generic: false })
}

/// Words of a picture challenge that a provider opens in its frame ("Select all images with…").
fn challenge_instruction(name: &str) -> bool {
    [
        "select all images",
        "select all squares",
        "select all matching",
        "select all photos",
        "select all pictures",
        "click each image",
        "click each picture",
        "click on every image",
        "choose all images",
        "pick all images",
        "select every image",
        "click and drag",
    ]
    .iter()
    .any(|phrase| name.contains(phrase))
}

/// A picture that a page's own challenge labels as the one to read.
fn image_challenge(name: &str) -> bool {
    ["captcha", "image challenge", "security challenge", "verification image", "characters in the image", "characters you see"]
        .iter()
        .any(|phrase| name.contains(phrase))
}

/// A field that asks for the characters of a picture.
fn character_field(name: &str) -> bool {
    ["characters in the image", "characters you see", "type the characters", "enter the characters", "captcha"]
        .iter()
        .any(|phrase| name.contains(phrase))
}
