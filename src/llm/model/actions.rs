use super::*;

/// Whether `kind` names an action the harness sends (`kind_of`): for an action the model asked for as a connected tool
/// (`run::misfiled`).
pub fn is_action_kind(kind: &str) -> bool {
    matches!(
        kind,
        "back" | "captcha" | "capture" | "choose" | "click" | "close_tab" | "double_click" | "download" | "drag" | "eval" | "fill" | "find" | "forward" | "hover" | "key" | "mail_code" | "navigate" | "new_tab" | "park_tab" | "paste" | "read" | "read_document" | "read_pages" | "recall" | "reload" | "resume" | "right_click" | "scroll" | "search" | "skill" | "stop" | "survey" | "switch_tab" | "triple_click" | "type" | "upload" | "wait"
    )
}

/// The kind an action is, with what it carries, once its fields are checked. `aimed` is the
/// point of the node the action targets, in place of any point the model wrote.
pub(super) fn kind_of(input: &RawAction, vp: &Viewport, aimed: Option<Point>) -> Result<Kind, String> {
    let point = |input: &RawAction| -> Result<(f64, f64), String> {
        match aimed {
            Some(p) => Ok((p.x, p.y)),
            None => point(input, vp),
        }
    };
    Ok(match input.kind.as_str() {
        "click" => {
            let (x, y) = point(input)?;
            Kind::Click { x, y, modifiers: modifiers(input)? }
        }
        "double_click" => {
            let (x, y) = point(input)?;
            Kind::DoubleClick { x, y, modifiers: modifiers(input)? }
        }
        "triple_click" => {
            let (x, y) = point(input)?;
            Kind::TripleClick { x, y, modifiers: modifiers(input)? }
        }
        "right_click" => {
            let (x, y) = point(input)?;
            Kind::RightClick { x, y, modifiers: modifiers(input)? }
        }
        "hover" => {
            let (x, y) = point(input)?;
            Kind::Hover { x, y, modifiers: modifiers(input)? }
        }
        "drag" => {
            let raw = input.path.as_deref().unwrap_or(&[]);
            if raw.len() < 2 {
                return Err("a drag needs a path of at least two points".to_string());
            }
            if raw.len() > MAX_PATH_POINTS {
                return Err(format!("the path has more than {MAX_PATH_POINTS} points"));
            }
            let mut path = Vec::with_capacity(raw.len());
            for p in raw {
                match (p.x, p.y) {
                    (Some(x), Some(y)) if inside(x, y, vp) => path.push(Point { x, y }),
                    (Some(x), Some(y)) => return Err(format!("the point ({x:.0}, {y:.0}) lies outside the {}x{} screenshot", vp.width, vp.height)),
                    _ => return Err("a point of the path has no x or y".to_string()),
                }
            }
            Kind::Drag { path, modifiers: modifiers(input)? }
        }
        "upload" => {
            let (x, y) = point(input)?;
            Kind::Upload { x, y, resource: input.resource.as_deref().unwrap_or("").trim().to_string(), file_name: String::new() }
        }
        "type" if input.vault.as_deref().is_some_and(|key| !key.trim().is_empty()) => {
            // The value is the runner's to put in: the model names the key and writes no text.
            Kind::Type { text: String::new(), secret: true, vault: input.vault.as_deref().map(|key| key.trim().to_string()) }
        }
        "recall" => {
            let key = input.key.as_deref().unwrap_or("").trim().to_string();
            if key.is_empty() {
                return Err("there is no saved answer named to recall".to_string());
            }
            Kind::Recall { key }
        }
        "skill" => {
            let name = input.name.as_deref().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return Err("there is no skill named to read".to_string());
            }
            Kind::Skill { name }
        }
        "captcha" => {
            let question = input.question.as_deref().unwrap_or("").trim().to_string();
            if question.chars().count() > MAX_CAPTCHA_QUESTION_CHARS {
                return Err(format!("the CAPTCHA question is longer than {MAX_CAPTCHA_QUESTION_CHARS} characters"));
            }
            Kind::Captcha { question }
        }
        "type" => {
            let text = input.text.clone().unwrap_or_default();
            if text.is_empty() {
                // Typing nothing is how a person empties a box: select what is in it, delete it.
                return Ok(Kind::Key { keys: "Control+a Backspace".to_string() });
            }
            if text == PRIVATE {
                return Err(NOT_KEPT.to_string());
            }
            if text.chars().count() > MAX_TYPE_CHARS {
                return Err(format!("the text is longer than {MAX_TYPE_CHARS} characters"));
            }
            Kind::Type { text, secret: input.secret.unwrap_or(false), vault: None }
        }
        "key" => {
            let keys = input.keys.as_deref().unwrap_or("").trim().to_string();
            if keys.is_empty() {
                return Err("there is no key to press".to_string());
            }
            if keys.split_whitespace().count() > MAX_KEY_TOKENS {
                return Err(format!("more than {MAX_KEY_TOKENS} keys"));
            }
            Kind::Key { keys }
        }
        "scroll" => {
            let (dx, dy) = (input.dx.unwrap_or(0.0), input.dy.unwrap_or(0.0));
            let moves = dx != 0.0 || dy != 0.0;
            // Straight to a height of the page; or, for a node and no distance, to where the node is, a third of the
            // screen down so what is round it shows too. The browser brings the node into view in whatever part of the
            // page holds it (a list beside a map scrolls, the page does not): the height is for a node it cannot find again.
            let to = match (input.to, aimed) {
                (Some(to), _) => Some(to.max(0.0).min(vp.page_height.max(0.0))),
                (None, Some(p)) if !moves => Some((p.y + vp.scroll_y - vp.height as f64 / 3.0).max(0.0)),
                _ => None,
            };
            if let Some(to) = to {
                return Ok(Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(to), node: None });
            }
            if !moves {
                return Err("there is no distance to scroll".to_string());
            }
            // A distance scrolls the part of the page that holds the node, whose centre is where the wheel turns when the
            // browser cannot find it again; or turns the wheel at the point given. With neither, the browser scrolls the
            // page's own scrolling part: the middle of the screen may be a map, which takes the wheel as a zoom, and a
            // scroll aimed there zooms the map and never moves the list beside it.
            let (x, y) = match (aimed, input.x, input.y) {
                (Some(p), _, _) => (Some(p.x), Some(p.y)),
                (None, Some(x), Some(y)) if inside(x, y, vp) => (Some(x), Some(y)),
                _ => (None, None),
            };
            Kind::Scroll {
                x,
                y,
                dx: dx.clamp(-MAX_SCROLL_PAGES * vp.width as f64, MAX_SCROLL_PAGES * vp.width as f64),
                dy: dy.clamp(-MAX_SCROLL_PAGES * vp.height as f64, MAX_SCROLL_PAGES * vp.height as f64),
                to: None,
                node: None,
            }
        }
        "read" => {
            if aimed.is_none() {
                return Err("read needs a target node".to_string());
            }
            Kind::Read
        }
        "wait" => Kind::Wait { ms: input.ms.unwrap_or(DEFAULT_WAIT_MS).clamp(MIN_WAIT_MS, MAX_WAIT_MS) },
        "navigate" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            if url.is_empty() {
                return Err("there is no address to go to".to_string());
            }
            if url.chars().count() > MAX_URL_CHARS {
                return Err("the address is too long".to_string());
            }
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")) {
                return Err(format!("{url:?} is not a web address: write it whole, starting with https://"));
            }
            Kind::Navigate { url }
        }
        "choose" => {
            let option = input.option.as_deref().unwrap_or("").trim().to_string();
            if option.is_empty() {
                return Err("there is no option to choose".to_string());
            }
            if option.chars().count() > MAX_LABEL_CHARS {
                return Err(format!("the option is longer than {MAX_LABEL_CHARS} characters"));
            }
            Kind::Choose { option, hint: String::new() }
        }
        "paste" => {
            let text = input.text.clone().unwrap_or_default();
            let table = input.table.clone().unwrap_or_default();
            let replace = input.replace.unwrap_or(false);
            let find = input.find.as_deref().map(str::trim).unwrap_or("").to_string();
            let width = table.first().map_or(0, Vec::len);
            if find.is_empty() && ((text.trim().is_empty() && table.is_empty()) || (replace && aimed.is_none())) {
                return Err("paste needs text or a table and replacing text needs an explicit target".into());
            }
            if !find.is_empty() && (replace || !table.is_empty() || find.len() > crate::TEXT_BYTES) {
                return Err("a paste that finds words takes only \"text\" for them, with no \"table\" or \"replace\", within the text budget".into());
            }
            if text.len() > crate::TEXT_BYTES || table.len() > 65_536 || (!table.is_empty() && width == 0) || width > 1024
                || table.iter().any(|row| row.len() != width) || table.iter().flatten().map(String::len).sum::<usize>() > crate::TEXT_BYTES || width.saturating_mul(table.len()) > 262_144 {
                return Err("paste exceeds its content limits or has a table with unequal row lengths".into());
            }
            Kind::Paste { text, table, replace, find }
        }
        "read_pages" => {
            let mut urls: Vec<String> = Vec::new();
            for url in input.urls.as_deref().unwrap_or(&[]).iter().map(|url| url.trim()) {
                let lower = url.to_ascii_lowercase();
                if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                    return Err(format!("{url:?} is not a web address to read: write it whole, starting with https://"));
                }
                if !urls.iter().any(|known| known == url) {
                    urls.push(url.to_string());
                }
            }
            if urls.is_empty() {
                return Err("there is no page to read".to_string());
            }
            if urls.len() > MAX_READ_PAGES {
                return Err(format!("more than {MAX_READ_PAGES} pages at once"));
            }
            let extract = input.extract.clone().unwrap_or_default();
            if extract.len() > 64 || extract.iter().map(String::len).sum::<usize>() > crate::TEXT_BYTES || extract.iter().any(|key| key.trim_start_matches('~').trim().is_empty()) {
                return Err("extract needs at most 64 non-empty column names".into());
            }
            Kind::ReadPages { urls, extract }
        }
        "search" => {
            let query = input.query.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
            if query.is_empty() {
                return Err("there is nothing to search for".to_string());
            }
            if query.chars().count() > MAX_SEARCH_CHARS {
                return Err(format!("the search is longer than {MAX_SEARCH_CHARS} characters: a few words find more"));
            }
            Kind::Search { query }
        }
        "read_document" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                return Err(format!("{url:?} is not a web address to read: write it whole, starting with https://"));
            }
            Kind::ReadDocument { url }
        }
        "back" => Kind::Back,
        "forward" => Kind::Forward,
        "reload" => Kind::Reload { hard: input.hard.unwrap_or(false) },
        "stop" => Kind::Stop,
        "find" => {
            let text = input.text.clone().unwrap_or_default();
            let text = text.trim().to_string();
            if text.is_empty() {
                return Err("there is no text to find".to_string());
            }
            if text.chars().count() > MAX_LABEL_CHARS {
                return Err(format!("the text to find is longer than {MAX_LABEL_CHARS} characters"));
            }
            Kind::Find { text, next: input.next.unwrap_or(false) }
        }
        "eval" => {
            let source = input.source.clone().unwrap_or_default();
            if source.trim().is_empty() {
                return Err("eval needs a script".to_string());
            }
            // Local computation and skill functions need no origin. Requests check their origin at the call.
            let given = input.origin.as_deref().map(str::trim).unwrap_or("");
            let origin = if given.is_empty() {
                String::new()
            } else {
                crate::repl::parse_origin(given).ok_or_else(|| "eval needs an origin that is https://host with no path, for sessionFetch".to_string())?
            };
            // Leave to change things is the person's to give, never the model's; which skills the script is given is the harness's.
            Kind::Eval { origin, source, write: false, skills: Vec::new(), allowed: Vec::new() }
        }
        "switch_tab" => Kind::SwitchTab { tab: input.tab.ok_or_else(|| "switch_tab needs the number of a tab from the list of tabs".to_string())? },
        "new_tab" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                return Err(format!("{url:?} is not a web address to open in a new tab: write it whole, starting with https://"));
            }
            Kind::NewTab { url, background: input.background.unwrap_or(false) }
        }
        "close_tab" => Kind::CloseTab { tab: input.tab },
        "park_tab" => Kind::ParkTab { tab: input.tab.ok_or_else(|| "park_tab needs the number of a tab from the list of tabs".to_string())? },
        "mail_code" => Kind::MailCode { want: if input.want.as_deref().map(str::trim) == Some("link") { crate::action::Want::Link } else { crate::action::Want::Code } },
        "capture" => Kind::Capture { name: clip_text(input.name.as_deref().unwrap_or("").trim(), MAX_LABEL_CHARS), whole: input.whole.unwrap_or(false) },
        "download" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            let lower = url.to_ascii_lowercase();
            if url.is_empty() {
                return Err("name the file to download by its url or by the link that leads to it. A control that is no link is clicked, and the file it downloads comes among FILES".to_string());
            }
            if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                return Err(format!("{url:?} is not a web address to download from: write it whole, starting with https://"));
            }
            Kind::Download { url }
        }
        "survey" => Kind::Survey,
        "resume" => Kind::Resume,
        _ => return Err("that is not an action the harness can send".to_string()),
    })
}

/// The keys held during the action, in one spelling (`Shift+Meta`), or empty for none.
fn modifiers(input: &RawAction) -> Result<String, String> {
    let text = input.modifiers.as_deref().unwrap_or("").trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let mut held: Vec<&str> = Vec::new();
    for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        let name = match part.to_ascii_lowercase().as_str() {
            "shift" => "Shift",
            "control" | "ctrl" => "Control",
            "alt" | "option" => "Alt",
            "meta" | "command" | "cmd" => "Meta",
            _ => return Err(format!("{part:?} is not a key that can be held (Shift, Control, Alt, Meta)")),
        };
        if !held.contains(&name) {
            held.push(name);
        }
    }
    Ok(held.join("+"))
}

/// The action's point, when it has one inside the screenshot.
fn point(input: &RawAction, vp: &Viewport) -> Result<(f64, f64), String> {
    match (input.x, input.y) {
        (Some(x), Some(y)) if inside(x, y, vp) => Ok((x, y)),
        (Some(x), Some(y)) => Err(format!("the point ({x:.0}, {y:.0}) lies outside the {}x{} screenshot", vp.width, vp.height)),
        _ => Err("the action has no point".to_string()),
    }
}

pub(super) fn inside(x: f64, y: f64, vp: &Viewport) -> bool {
    x.is_finite() && y.is_finite() && x >= 0.0 && x <= vp.width as f64 && y >= 0.0 && y <= vp.height as f64
}

/// Binds a point action to the survey screen its point was measured on: the browser scrolls
/// there before the action. Typing and keys follow the action before them.
pub(super) fn place_on_screen(action: &mut Action, screen: Option<u32>, vp: &Viewport, screens: &[f64]) -> Result<(), String> {
    let Some(screen) = screen else { return Ok(()) };
    if action.point().is_none() || screens.is_empty() {
        return Ok(());
    }
    let index = screen.max(1) as usize;
    if index > screens.len() {
        return Err(format!("there is no screen {screen} (the survey has {})", screens.len()));
    }
    action.scroll_to = Some(screens[index - 1]);
    action.page_height = vp.page_height;
    action.zone = index as u32;
    Ok(())
}

/// What a click does beyond the click, when the model said and the action is a click.
pub(super) fn commit_of(input: &RawAction, kind: &Kind) -> Commit {
    if !matches!(kind, Kind::Click { .. }) {
        return Commit::None;
    }
    match input.commit.as_deref().map(str::trim) {
        Some("next") => Commit::Next,
        Some("send") => Commit::Send,
        Some("pay") => Commit::Pay,
        Some("post") => Commit::Post,
        Some("delete") => Commit::Delete,
        Some("create_account") => Commit::CreateAccount,
        Some("attest") => Commit::Attest,
        _ => Commit::None,
    }
}
