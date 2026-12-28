//! The small steps of a request: reading it, telling what was understood, noticing a stop.

use super::{host::RunHost, *};

/// The page the person has open as they ask, when it is a web page: its address and title, as the
/// platform shows them to the person (`RunHost::page_in_view`). The sheet starts there, as it is,
/// when the request is about it or its site.
pub(super) fn in_view(host: &dyn RunHost) -> Option<(String, String)> {
    let (address, title) = host.page_in_view()?;
    let web = address.starts_with("https://") || address.starts_with("http://");
    web.then_some((address, title))
}

/// Reads the request into its sheet on a thread of its own, while the router decides.
pub(super) fn read(
    options: &RunOptions,
    task: &Task,
    conversation: &str,
    carried: Option<&Carried>,
    page: Option<(String, String)>,
) -> Receiver<Result<Sheet, String>> {
    let (sent, got) = mpsc::channel();
    let model = options.client(options.reader());
    let profile = options.profile.clone();
    let language = options.language.clone();
    let (goal, autonomy) = (task.goal.clone(), task.autonomy);
    // The sheet is told which tools the run has: one that reaches the site the request names gives what
    // the site's pages give, so the run need not start on that site. The computer's clock is not one
    // of them, and the sheet is not told of it: it is the run's to read, not a way to a site.
    let tools: Vec<_> = task
        .tools
        .iter()
        .filter(|tool| tool.id != crate::tools::clock::TOOL_ID)
        .cloned()
        .collect();
    let skills = task.skills.clone();
    let conversation = conversation.to_owned();
    let in_force = carried.map(intake::in_force).unwrap_or_default();
    thread::spawn(move || {
        let sheet = intake::understand_in_view(
            &model,
            &goal,
            &profile,
            &[],
            &conversation,
            &in_force,
            autonomy,
            &language,
            &tools,
            &skills,
            page.as_ref()
                .map(|(address, title)| (address.as_str(), title.as_str())),
        )
        .map_err(|error| phrase("The request could not be understood: {}", &[&error]));
        let _ = sent.send(sheet);
    });
    got
}

/// The person sees what was understood of the request as soon as it is.
pub(super) fn tell(teller: &Teller, summary: &str, task: &Task) {
    let mut detail = Vec::new();
    if let Some(url) = task.start_url.as_deref().filter(|url| !url.is_empty()) {
        detail.push(phrase("Starting at {}", &[&url]));
    }
    if !task.done_when.trim().is_empty() {
        detail.push(phrase("Done when {}", &[&task.done_when.trim()]));
    }
    let text = match summary.trim() {
        "" => t("Understood."),
        summary => summary,
    };
    note(teller, text, detail.join("\n"));
}

pub(super) fn note(teller: &Teller, text: &str, detail: String) {
    teller.tell(Told::Note {
        text: text.to_owned(),
        detail,
    });
}

pub(super) fn check(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        Err("Stopped.".into())
    } else {
        Ok(())
    }
}

/// What comes on `receiver` within `wait`, looking for a stop meanwhile; `None` when nothing came
/// in time or the sender went away.
pub(super) fn wait_for<T>(
    receiver: &Receiver<T>,
    wait: Duration,
    cancelled: &AtomicBool,
) -> Result<Option<T>, String> {
    let deadline = Instant::now().checked_add(wait);
    loop {
        check(cancelled)?;
        let slice = deadline.map_or(Duration::from_millis(100), |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100))
        });
        match receiver.recv_timeout(slice) {
            Ok(value) => return Ok(Some(value)),
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) => {
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    return Ok(receiver.try_recv().ok());
                }
            }
        }
    }
}
