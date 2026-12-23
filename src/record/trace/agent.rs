use super::*;

impl Agent {
    /// Writes every step of every run to a folder under `dir`, one folder per run.
    pub fn with_trace_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.trace = Some(Tracer::new(dir));
        self
    }

    /// Keeps the picture of the screen the run ended on, looked at after the last actions of its final plan (`closing.jpg`).
    /// The pictures of the steps are what the model saw, which is the screen before those actions: without this one the screen
    /// the person is left with is in no picture of the run. A trace that cannot be written never stops the run.
    pub fn record_closing(&self, id: &str, screenshot: &str, url: &str, title: &str) {
        let Some(tracer) = &self.trace else { return };
        let _ = tracer.record_closing(id, screenshot, url, title);
    }

    /// Keeps the picture of one of the screens the run brought into view at its end, for the lines its answer was read from.
    pub fn record_closing_frame(&self, id: &str, n: usize, screenshot: &str) {
        let Some(tracer) = &self.trace else { return };
        let _ = tracer.record_closing_frame(id, n, screenshot);
    }

    /// Writes the run's state, so a run the app lost can be taken up again (`state.rs`): after
    /// every entry of the trace, and when the person writes, since their words are part of it.
    pub(crate) fn save_state(&self, s: &Session) {
        let Some(tracer) = &self.trace else { return };
        let state = crate::state::RunState::of(s, &s.page_url, &s.page_title);
        let json = if s.unsaid.is_empty() {
            serde_json::to_vec(&state)
        } else {
            serde_json::to_value(&state).and_then(|mut state| {
                s.unsaid.out_of_state(&mut state);
                serde_json::to_vec(&state)
            })
        };
        if let Ok(json) = json {
            let _ = tracer.write_state(&s.id, &json);
        }
    }

    /// Writes one entry of the run to the trace, with the decision model's calls made since the
    /// last entry before the step's own. A trace that cannot be written never stops the run.
    pub(crate) fn record(&self, s: &mut Session, mut entry: StepTrace, screenshot: &str, survey: &[SurveyScreen], page: Option<&PageMap>, actions: &[Action], calls: Vec<ModelCall>) {
        let mut all = std::mem::take(&mut s.pending_calls);
        all.extend(calls);
        entry.folded_turns = std::mem::take(&mut s.folded_now);
        s.folds_total += entry.folded_turns;
        entry.kept_turns = s.memory.len();
        let Some(tracer) = &self.trace else { return };
        if let Some(map) = page {
            entry.page_nodes = map.nodes.len();
            entry.page_controls = map.controls();
        }
        let now = SystemTime::now();
        entry.started_at = rfc3339(s.step_started);
        entry.ended_at = rfc3339(now);
        entry.duration_ms = now.duration_since(s.step_started).unwrap_or_default().as_millis() as i64;
        // Where time went that was not the model's thinking, in a log of its own (`stalls.jsonl`): a model call that was slow or retried,
        // and a step that took over twice what the run's steps usually take.
        for call in all.iter().filter(|call| call.latency_ms > SLOW_CALL_MS || call.http_attempts > 1) {
            self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "model_call", "model": call.model, "call": call.kind, "ms": call.latency_ms, "attempts": call.http_attempts}));
        }
        let usual = {
            let mut earlier = s.step_ms.clone();
            earlier.sort_unstable();
            (earlier.len() >= 3).then(|| earlier[earlier.len() / 2])
        };
        if let Some(usual) = usual.filter(|usual| entry.duration_ms > (*usual * 2).max(SLOW_STEP_MS)) {
            let model: i64 = all.iter().map(|call| call.latency_ms).sum();
            let acting: i64 = entry.results.iter().map(|result| result.ms as i64).sum();
            self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "step_gap", "ms": entry.duration_ms, "usualMs": usual, "modelMs": model, "actMs": acting}));
        }
        s.step_ms.push(entry.duration_ms);
        // What the harness did not send, and why, one event each (`events.jsonl`).
        for line in &entry.dropped {
            self.log_event(s, "dropped", serde_json::json!({"detail": crate::ask::clip(line, 300)}));
        }
        if entry.stale > 0 {
            self.log_event(s, "stale", serde_json::json!({"count": entry.stale}));
        }
        entry.actions = traced_actions(actions);
        s.unsaid.out_of_step(&mut entry, &mut all);
        // A write that fails is the operator's to notice from the folder; the run goes on.
        let viewport = entry.viewport;
        let _ = tracer.record(&s.id, &entry, screenshot, survey, page.map(|map| (map, &viewport)), actions, &all);
        s.page_url = entry.url.clone();
        s.page_title = entry.title.clone();
        self.save_state(s);
    }
}
