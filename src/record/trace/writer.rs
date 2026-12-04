use super::*;

impl Tracer {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Tracer { dir: dir.into() }
    }

    /// The run's folder, made if it is not there.
    fn folder(&self, id: &str) -> Result<PathBuf, String> {
        let dir = self.dir.join(id);
        fs::create_dir_all(&dir).map_err(|e| format!("make trace folder: {e}"))?;
        Ok(dir)
    }

    /// Writes files into the run's folder.
    fn write_files(&self, id: &str, files: &[(String, Vec<u8>)]) -> Result<(), String> {
        let dir = self.folder(id)?;
        for (name, data) in files {
            fs::write(dir.join(name), data).map_err(|e| format!("write {name}: {e}"))?;
        }
        Ok(())
    }

    /// Writes the run's state (`state.json`) whole or not at all: a run stopped in the middle of
    /// the write leaves the state of the step before, never half of one.
    pub fn write_state(&self, id: &str, json: &[u8]) -> Result<(), String> {
        let dir = self.folder(id)?;
        let tmp = dir.join("state.json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("write state: {e}"))?;
        fs::rename(&tmp, dir.join("state.json")).map_err(|e| format!("keep state: {e}"))
    }

    /// Appends one line to a stream of the run's folder (`checks.jsonl`, `events.jsonl`, `frames.jsonl`,
    /// `stalls.jsonl`), when it happens and never rewritten, so a run the watchdog kills keeps what it wrote.
    /// Each line is one JSON object with its time, `t`. A stream stops at `MAX_STREAM_BYTES` with one last line
    /// that says so.
    pub fn append(&self, id: &str, stream: &str, line: &serde_json::Value) -> Result<(), String> {
        let dir = self.folder(id)?;
        let path = dir.join(stream);
        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let mut object = match line {
            serde_json::Value::Object(map) => map.clone(),
            other => {
                let mut map = serde_json::Map::new();
                map.insert("value".to_string(), other.clone());
                map
            }
        };
        if size >= MAX_STREAM_BYTES {
            // Said once, that the stream stopped; a marker file remembers that it was said.
            let marker = dir.join(format!("{stream}.stopped"));
            if fs::OpenOptions::new().write(true).create_new(true).open(&marker).is_err() {
                return Ok(());
            }
            object.clear();
            object.insert("truncated".to_string(), serde_json::Value::Bool(true));
        }
        object.insert("t".to_string(), serde_json::Value::String(rfc3339(SystemTime::now())));
        let mut text = serde_json::to_string(&serde_json::Value::Object(object)).map_err(|e| format!("encode {stream}: {e}"))?;
        text.push('\n');
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| format!("open {stream}: {e}"))?;
        file.write_all(text.as_bytes()).map_err(|e| format!("write {stream}: {e}"))
    }

    /// Writes the run's start and the prompt the model is given.
    pub fn record_session(&self, id: &str, system: &str, info: &SessionTrace<'_>) -> Result<(), String> {
        let session = serde_json::to_vec_pretty(info).map_err(|e| format!("encode session.json: {e}"))?;
        self.write_files(id, &[("system.txt".to_string(), system.as_bytes().to_vec()), ("session.json".to_string(), session)])
    }

    /// Writes the screen a run ended on: the picture (`closing.jpg`) and the page's address and title (`closing.json`).
    pub fn record_closing(&self, id: &str, screenshot: &str, url: &str, title: &str) -> Result<(), String> {
        let raw = change::decode_data_url(screenshot)?;
        let extension = if screenshot.split(',').next().is_some_and(|head| head.contains("png")) { "png" } else { "jpg" };
        let page = serde_json::json!({"url": url, "title": title, "at": rfc3339(SystemTime::now())});
        let page = serde_json::to_vec_pretty(&page).map_err(|e| format!("encode closing.json: {e}"))?;
        self.write_files(id, &[(format!("closing.{extension}"), raw), ("closing.json".to_string(), page)])
    }

    /// Writes one of the pictures of the screens a run brought into view at its end (`closing-N.jpg`), N from 1.
    pub fn record_closing_frame(&self, id: &str, n: usize, screenshot: &str) -> Result<(), String> {
        let raw = change::decode_data_url(screenshot)?;
        let extension = if screenshot.split(',').next().is_some_and(|head| head.contains("png")) { "png" } else { "jpg" };
        self.write_files(id, &[(format!("closing-{n}.{extension}"), raw)])
    }

    /// Writes one entry: what the page reported and the model decided, every model call, the
    /// screenshot and the same screenshot with each action drawn on it (a survey's screens
    /// likewise), and a line of the timeline. `actions` are the entry's actions as sent.
    pub fn record(&self, id: &str, entry: &StepTrace, screenshot: &str, survey: &[SurveyScreen], page: Option<(&PageMap, &Viewport)>, actions: &[Action], calls: &[ModelCall]) -> Result<(), String> {
        let name = format!("{:03}", entry.seq);
        let mut files = vec![(format!("{name}.json"), serde_json::to_vec_pretty(entry).map_err(|e| format!("encode entry: {e}"))?)];
        if let Some((map, viewport)) = page {
            files.push((format!("{name}.page.txt"), map.text(viewport).into_bytes()));
        }
        if !calls.is_empty() {
            files.push((format!("{name}.model.json"), serde_json::to_vec_pretty(calls).map_err(|e| format!("encode calls: {e}"))?));
        }
        // The answer whole, in a file of its own: the timeline clips it, and whoever judges the run reads all of it.
        if let Some(answer) = entry.answer.as_deref().filter(|answer| !answer.trim().is_empty()) {
            files.push(("answer.txt".to_string(), answer.as_bytes().to_vec()));
        }
        if let Some(comma) = screenshot.find(',') {
            let extension = if screenshot[..comma].contains("png") { "png" } else { "jpg" };
            if let Ok(raw) = change::decode_data_url(screenshot) {
                files.push((format!("{name}.{extension}"), raw));
            }
            if actions.iter().any(|a| a.point().is_some())
                && let Ok(marked) = mark::mark_screenshot(screenshot, actions)
                && let Ok(raw) = change::decode_data_url(&marked)
            {
                files.push((format!("{name}.marked.jpg"), raw));
            }
        }
        for (i, screen) in survey.iter().enumerate() {
            let Ok(raw) = change::decode_data_url(&screen.screenshot) else { continue };
            let stem = format!("{name}.survey{}", i + 1);
            files.push((format!("{stem}.jpg"), raw));
            let here: Vec<Action> = actions.iter().filter(|a| a.scroll_to == Some(screen.scroll_y)).cloned().collect();
            if here.iter().any(|a| a.point().is_some())
                && let Ok(marked) = mark::mark_screenshot(&screen.screenshot, &here)
                && let Ok(raw) = change::decode_data_url(&marked)
            {
                files.push((format!("{stem}.marked.jpg"), raw));
            }
        }
        self.write_files(id, &files)?;
        let dir = self.folder(id)?;
        let mut timeline = fs::OpenOptions::new().append(true).create(true).open(dir.join("timeline.txt")).map_err(|e| format!("open timeline: {e}"))?;
        writeln!(timeline, "{}", timeline_line(entry, actions, calls)).map_err(|e| format!("write timeline: {e}"))
    }
}
