//! Numeric timing, identifiers and allowlisted reasons only. Never serialize a
//! request, response, model script, account, cookie, cell or URL into this stream.
use crate::run::Agent;
use serde_json::{Value, json};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(crate) fn reason(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    for (needle, reason) in [
        ("human verification required", "human_verification"),
        ("still loading", "loading"),
        ("empty viewport", "empty_viewport"),
        ("changed during", "changed_during_observation"),
        ("commit the navigation", "pending_navigation"),
        ("regular web page", "not_web_page"),
        ("internet_disconnected", "offline"),
        ("name_not_resolved", "dns"),
        ("connection_reset", "connection_reset"),
        ("err_aborted", "navigation_aborted"),
        ("readable page", "page_unreadable"),
        ("timed out", "timeout"),
        ("timeout", "timeout"),
        ("sign in", "sign_in"),
        ("http 401", "unauthorized"),
        ("http 403", "forbidden"),
        ("http 404", "not_found"),
        ("http 429", "rate_limited"),
        ("cancel", "cancelled"),
        ("stopped", "stopped"),
        ("unverified", "unverified"),
        ("no paste", "paste_not_sent"),
        ("already has", "conflict"),
        ("read only", "read_only"),
        ("permission", "permission"),
    ] {
        if lower.contains(needle) {
            return reason;
        }
    }
    if lower.is_empty() { "none" } else { "other" }
}

impl Agent {
    pub(crate) fn connect_diagnostics(&self, id: &str, browser: &mut dyn super::RunBrowser) {
        let (Some(trace), Some(handle)) = (self.trace.clone(), self.session(id)) else {
            return;
        };
        browser.set_diagnostics(std::sync::Arc::new(move |mut event| {
            let Ok(s) = handle.lock() else { return };
            event["id"] = json!(s.id);
            event["step"] = json!(s.step);
            event["seq"] = json!(s.seq);
            event["timeMs"] = json!(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis());
            event["schema"] = json!(1);
            let _ = trace.append(&s.id, "diagnostics.jsonl", &event);
        }));
    }

    pub(super) fn diagnostic(&self, id: &str, mut event: Value) {
        if self.trace.is_none() {
            return;
        }
        if let Some(handle) = self.session(id) {
            let s = handle.lock().unwrap();
            event["timeMs"] = json!(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis());
            event["schema"] = json!(1);
            self.log_stream(&s, "diagnostics.jsonl", event);
        }
    }

    pub(super) fn timed(&self, id: &str, phase: &str, started: Instant, error: Option<&str>) {
        self.diagnostic(
            id,
            json!({"phase":phase, "elapsedMs":started.elapsed().as_millis(),
            "ok":error.is_none(), "failure":error.map(reason)}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn errors_do_not_echo_addresses_or_credentials() {
        assert_eq!(
            reason("net::ERR_INTERNET_DISCONNECTED https://private/?token=secret"),
            "offline"
        );
        assert_eq!(reason("user content here"), "other");
    }
}
