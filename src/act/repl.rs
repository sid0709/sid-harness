//! A short script run with one origin's login. The script calls `sessionFetch`; the browser sends
//! that origin's cookies and returns only the status and the text. No tab is opened.

mod js;

use std::collections::BTreeMap;
use std::time::Duration;

/// One cookie from the profile. The value is used to make the request and is not shown.
#[derive(Clone)]
pub struct SessionCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
}

/// What one `sessionFetch` asks the profile to send.
pub struct FetchCall {
    pub url: String,
    pub method: String,
    pub body: String,
    pub headers: Vec<(String, String)>,
    pub cookie: String,
}

/// What the site answered.
pub struct FetchReply {
    pub status: u16,
    pub text: String,
}

const MAX_SOURCE: usize = 16_000;

/// Whether the script asks to change something (anything other than a read).
pub fn writes(source: &str) -> bool {
    let folded = source.to_ascii_uppercase();
    [
        "\"POST\"",
        "\"PUT\"",
        "\"PATCH\"",
        "\"DELETE\"",
        "'POST'",
        "'PUT'",
        "'PATCH'",
        "'DELETE'",
    ]
    .iter()
    .any(|method| folded.contains(method))
}

/// The https origins the cookies belong to, one each, for the model. Values are not included.
pub fn origins(cookies: &[SessionCookie]) -> Vec<String> {
    let mut hosts = BTreeMap::<String, ()>::new();
    for cookie in cookies {
        let host = cookie
            .domain
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if host.is_empty() || host.contains([' ', '/', ':']) {
            continue;
        }
        hosts.insert(format!("https://{host}"), ());
    }
    hosts.into_keys().take(80).collect()
}

/// Runs `source` for `origin`, sending cookies with each `sessionFetch`.
pub fn run(origin: &str, source: &str, cookies: &[SessionCookie]) -> Result<String, String> {
    run_with(origin, source, cookies, &mut |call| http(call))
}

/// [`run`], with `fetch` in place of the network. Tests use this.
pub fn run_with(
    origin: &str,
    source: &str,
    cookies: &[SessionCookie],
    fetch: &mut dyn FnMut(&FetchCall) -> Result<FetchReply, String>,
) -> Result<String, String> {
    let origin = parse_origin(origin)?;
    let source = source.trim();
    if source.is_empty() {
        return Err("the script is empty".into());
    }
    if source.chars().count() > MAX_SOURCE {
        return Err(format!("the script is longer than {MAX_SOURCE} characters"));
    }
    let folded = source.to_ascii_lowercase();
    if folded.contains("document.cookie") || folded.contains("cookiestore") {
        return Err("a script may not read cookies; sessionFetch sends the login for you".into());
    }
    let source = strip_await(&source);
    js::execute(&origin, &source, cookies, fetch)
}

fn http(call: &FetchCall) -> Result<FetchReply, String> {
    let mut config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)));
    if let Some(proxy) = ureq::Proxy::try_from_env() {
        config = config.proxy(Some(proxy));
    }
    let agent: ureq::Agent = config.build().into();
    let send = |mut request: ureq::RequestBuilder<ureq::typestate::WithBody>| {
        request = request.header("Cookie", &call.cookie);
        for (name, value) in &call.headers {
            request = request.header(name, value);
        }
        if call.body.is_empty() {
            request.send_empty()
        } else {
            request.send(call.body.as_bytes())
        }
    };
    let read = |mut request: ureq::RequestBuilder<ureq::typestate::WithoutBody>| {
        request = request.header("Cookie", &call.cookie);
        for (name, value) in &call.headers {
            request = request.header(name, value);
        }
        request.call()
    };
    let response = match call.method.as_str() {
        "POST" => send(agent.post(&call.url)),
        "PUT" => send(agent.put(&call.url)),
        "PATCH" => send(agent.patch(&call.url)),
        "DELETE" => read(agent.delete(&call.url)),
        "HEAD" => read(agent.head(&call.url)),
        _ => read(agent.get(&call.url)),
    };
    let mut response = response.map_err(|error| format!("the request failed: {error}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("the answer could not be read: {error}"))?;
    Ok(FetchReply { status, text })
}

pub(super) fn cookie_header(host: &str, path: &str, cookies: &[SessionCookie]) -> String {
    cookies
        .iter()
        .filter(|cookie| domain_matches(&cookie.domain, host) && path_matches(&cookie.path, path))
        .map(|cookie| format!("{}={}", cookie.name, cookie.value))
        .collect::<Vec<_>>()
        .join("; ")
}

fn domain_matches(domain: &str, host: &str) -> bool {
    let domain = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    !domain.is_empty() && (host == domain || host.ends_with(&format!(".{domain}")))
}

fn path_matches(cookie_path: &str, path: &str) -> bool {
    let cookie_path = if cookie_path.is_empty() {
        "/"
    } else {
        cookie_path
    };
    path.starts_with(cookie_path)
}

fn parse_origin(origin: &str) -> Result<String, String> {
    let origin = origin.trim().trim_end_matches('/');
    let rest = origin
        .strip_prefix("https://")
        .ok_or("the origin must start with https://")?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return Err("the origin must be https://host with no path".into());
    }
    Ok(format!("https://{rest}"))
}

pub(super) fn parse_url(url: &str) -> Result<(String, String, String), String> {
    let rest = url
        .trim()
        .strip_prefix("https://")
        .ok_or("sessionFetch needs an https address")?;
    if rest.contains([' ', '@']) {
        return Err("that address is not one sessionFetch can open".into());
    }
    let (hostport, raw_path) = rest
        .split_once('/')
        .map(|(host, path)| (host, format!("/{path}")))
        .unwrap_or((rest, "/".into()));
    if hostport.is_empty() || hostport.contains(['?', '#']) {
        return Err("sessionFetch needs a host".into());
    }
    let host = hostport.split(':').next().unwrap_or(hostport).to_string();
    let path = raw_path.split(['?', '#']).next().unwrap_or("/").to_string();
    Ok((format!("https://{hostport}"), host, path))
}

fn strip_await(source: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut escape = false;
    let chars: Vec<char> = source.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if let Some(mark) = quote {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == mark {
                quote = None;
            }
            index += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            out.push(ch);
            index += 1;
            continue;
        }
        if chars[index..].starts_with(&['a', 'w', 'a', 'i', 't']) {
            let before = index == 0 || !chars[index - 1].is_ascii_alphanumeric();
            let after = chars
                .get(index + 5)
                .is_none_or(|next| !next.is_ascii_alphanumeric());
            if before && after {
                index += 5;
                continue;
            }
        }
        out.push(ch);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests;
