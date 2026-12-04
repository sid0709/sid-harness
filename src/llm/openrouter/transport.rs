use super::*;

/// The production [`Transport`]: a pooled ureq agent that returns a response for every status
/// (so an error body is read, not swallowed) and honours `HTTPS_PROXY`/`HTTP_PROXY` from the
/// environment. A MITM proxy's CA must be trusted by the process for TLS to pass.
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl Default for UreqTransport {
    fn default() -> Self {
        UreqTransport::with_timeout(REQUEST_TIMEOUT)
    }
}

impl UreqTransport {
    /// A transport whose every attempt is given up after `timeout`: for a call that is worth less
    /// than the wait (the choice of how a request goes, which is made in a second or not at all).
    pub fn with_timeout(timeout: Duration) -> Self {
        let mut config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(timeout));
        if let Some(proxy) = ureq::Proxy::try_from_env() {
            config = config.proxy(Some(proxy));
        }
        UreqTransport { agent: config.build().into() }
    }
}

impl Transport for UreqTransport {
    fn post(&self, url: &str, bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
        let mut response = self
            .agent
            .post(url)
            .header("Authorization", bearer)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| Error::new(ErrorKind::Transport, format!("call model: {e}")))?;
        let status = response.status().as_u16();
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
        let text = response.body_mut().read_to_string().map_err(|e| Error::new(ErrorKind::Transport, format!("read model response: {e}")))?;
        Ok(HttpResponse { status, body: text, retry_after })
    }

    fn post_stream(&self, url: &str, bearer: &str, body: &[u8], on_line: &mut dyn FnMut(&str)) -> Result<HttpResponse, Error> {
        use std::io::BufRead;
        let mut response = self
            .agent
            .post(url)
            .header("Authorization", bearer)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| Error::new(ErrorKind::Transport, format!("call model: {e}")))?;
        let status = response.status().as_u16();
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
        if !(200..300).contains(&status) {
            let text = response.body_mut().read_to_string().map_err(|e| Error::new(ErrorKind::Transport, format!("read model response: {e}")))?;
            return Ok(HttpResponse { status, body: text, retry_after });
        }
        for line in std::io::BufReader::new(response.body_mut().as_reader()).lines() {
            on_line(&line.map_err(|e| Error::new(ErrorKind::Transport, format!("read model response: {e}")))?);
        }
        Ok(HttpResponse { status, body: String::new(), retry_after })
    }
}
