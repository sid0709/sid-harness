//! When the run looks at its page: once the page has come to rest after what was done to it. A look taken too early is the dear
//! mistake, for the model then decides on half a page; a look that waits for the clock is late on every page that was done long ago.
//!
//! The page is at rest when its document has come, nothing of it changed for a moment, nothing of it is on its way in or out (all
//! three from the page script, `see/page_rest.js`), and nothing it asked the network for since the run touched it is still to come
//! (`Page::asked`, from the platform). A page that never rests costs its limit and no more, and what it does by itself, whether it
//! is touched or not (a poll, a film, a ticker), is not waited for at all: the time between a look and the next touch tells it.

use std::time::{Duration, Instant};

use serde_json::json;

use super::{Asked, Pace, Page, PageId};

#[cfg(test)]
mod tests;

/// How long nothing of the page may have changed, and the soonest a look comes after the last thing the run did to it.
#[derive(Clone, Copy)]
struct Calm {
    still: Duration,
    least: Duration,
}

/// Where the platform tells what the page still asks for.
const TOLD: Calm = Calm { still: Duration::from_millis(100), least: Duration::from_millis(150) };
/// Where it does not, or where that does not say what is still to come: an answer may come a while after the page last moved.
const UNTOLD: Calm = Calm { still: Duration::from_millis(250), least: Duration::from_millis(300) };
/// The soonest look after something was typed into a field that gives suggestions: pages ask for them when the typing has paused.
const SUGGESTED: Duration = Duration::from_millis(400);
/// What a page does with an answer shows this soon after it came.
const TAKEN_IN: Duration = Duration::from_millis(80);
/// A request that is open for longer is one that stays open, and brings what it brings when it likes. Until then a look is not worth
/// taking: it would see the page as it was.
const STAYS_OPEN: Duration = Duration::from_millis(1500);
/// A page that loads and has stood still for so long shows what it has: what it still asks for may be nobody's but its makers'.
const SHOWS: Duration = Duration::from_millis(800);
/// How long the page is given: to be still after something was done to it, and while it comes from the network.
const MOST: Duration = Duration::from_millis(800);
const MOST_LOADING: Duration = Duration::from_secs(3);
/// How long a document whose text is there is waited for until all of it is (its pictures, its frames).
pub(super) const WHOLE: Duration = Duration::from_millis(1250);
/// How soon the platform is asked again for what is still to come.
const AGAIN: Duration = Duration::from_millis(20);
/// The page is asked in turns of no more than this, between which the person is told that it takes a while.
const TURN: Duration = Duration::from_secs(1);
/// How long a page that changed during a wait the model planned must have stood still for the wait to be over: longer than the
/// pauses of one that counts, or that says how far it has come.
const CAME: Duration = Duration::from_millis(1500);
/// How soon the page is looked at again for such a change.
const WATCH: Duration = Duration::from_millis(250);

/// What was done to the page that it may not have answered yet.
#[derive(Clone, Copy, Debug)]
pub(super) struct Touched {
    /// When it began, and when the last of it was done.
    pub first: Instant,
    pub last: Instant,
    /// The last of it was something typed.
    pub typed: bool,
    /// The run has looked at the page since, and it was not at rest.
    pub seen: bool,
}

/// What a look finds before it: what was done to the page, when the run looked at it before, and whether the page is new to it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Before {
    pub touched: Option<Touched>,
    pub looked: Option<Instant>,
    pub new: bool,
}

impl Before {
    /// How long ago the time began and ended in which nobody did anything to the page. Its last two seconds tell enough.
    fn alone(&self) -> Option<(Duration, Duration)> {
        let to = self.touched.filter(|touched| !touched.seen)?.first.elapsed();
        Some((self.looked?.elapsed().min(to + Duration::from_secs(2)), to))
    }
}

/// What the page's requests say of its rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Net {
    /// Nothing: the platform does not tell, or the page asks for something all the time, whether it is touched or not.
    Untold,
    /// The page is on its way to another document.
    Leaving,
    /// It asked for something since it was touched, and has no answer yet, or has had it only just now.
    Awaited,
    /// Nothing it asked for is waited for, but something is open that may bring more: a channel, a request nobody answers.
    Open,
    Quiet,
}

/// What the page `asked` for says of it, when the run touched it `touched` ago, after a time from and to so long ago in which nobody
/// did anything to it. With no touch, everything it asked for counts.
fn net(asked: Option<&[Asked]>, touched: Option<Duration>, alone: Option<(Duration, Duration)>) -> Net {
    let Some(asked) = asked else { return Net::Untold };
    if asked.iter().any(|one| one.leaves && one.ended.is_none() && one.began < MOST_LOADING) {
        return Net::Leaving;
    }
    if let Some((from, to)) = alone {
        let by_itself = asked.iter().filter(|one| !one.stays && one.began > to && one.began < from).count();
        if by_itself >= 2 && by_itself as f64 >= from.saturating_sub(to).as_secs_f64() {
            return Net::Untold;
        }
    }
    let mut since = asked.iter().filter(|one| !one.stays && touched.is_none_or(|touched| one.began <= touched));
    if since.any(|one| one.ended.map_or(one.began < STAYS_OPEN, |ended| ended < TAKEN_IN)) {
        Net::Awaited
    } else if asked.iter().any(|one| one.ended.is_none()) {
        Net::Open
    } else {
        Net::Quiet
    }
}

/// What a wait for the page's rest came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rest {
    /// The page is at rest, and the platform knows of nothing that is still to come to it.
    pub known: bool,
    pub ms: u64,
}

/// Waits as long as the model planned, or until what it waits for has come: the page went to another document, or it changed since
/// the wait began, stands still again and is owed no answer. Whether it was over before its time. A planned wait took all of it
/// before, nine seconds each in 140 saved runs, though the page was another by the next look in most of that time (2026-12-24).
/// A page that stays as it is, one that never rests, and one of a platform that does not tell what it asked for are waited for to
/// the end: a wait for something slow that ended early would only be planned again.
pub(super) fn wait_for_news(page: &dyn Page, pace: &Pace, time: Duration) -> Result<bool, String> {
    if time <= CAME {
        return pace.wait(time).map(|()| false);
    }
    let began = Instant::now();
    let document = || page.frame(PageId::Run).ok().map(|frame| frame.document);
    let first = document();
    while began.elapsed() < time {
        pace.wait(WATCH.min(time.saturating_sub(began.elapsed())))?;
        let shows = document();
        // The look that follows waits for the new document to come whole.
        if shows.is_some() && shows != first {
            return Ok(true);
        }
        let owed = |asked: Vec<Asked>| asked.iter().any(|one| !one.stays && one.ended.is_none_or(|ended| ended < TAKEN_IN));
        if page.asked(PageId::Run).is_none_or(owed) {
            continue;
        }
        // It is asked how it is, and waits for nothing itself. One that cannot say is asked again.
        let Ok(at) = page.script(PageId::Run, "rest", json!({"still": CAME.as_millis() as u64, "most": 0})) else { continue };
        let changed = at["quiet"].as_u64().is_some_and(|quiet| Duration::from_millis(quiet) < began.elapsed());
        if changed && at["still"] == true && at["loading"] != true && at["restless"] != true {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Waits until the page is at rest. A page to which nothing was done, and which the run knows, is only asked how it is. `late` is
/// called when it takes a while. An error is a page that went away meanwhile: it is another document now.
pub(super) fn come_to_rest(page: &dyn Page, pace: &Pace, before: &Before, late: &mut dyn FnMut()) -> Result<Rest, String> {
    let began = Instant::now();
    let millis = |duration: Duration| duration.as_millis() as u64;
    let hear = || net(page.asked(PageId::Run).as_deref(), before.touched.map(|touched| touched.first.elapsed()), before.alone());
    let mut loading = before.new;
    let mut told = hear();
    loop {
        let most = match before.touched {
            _ if loading || told == Net::Leaving => MOST_LOADING,
            Some(_) if told == Net::Awaited => STAYS_OPEN,
            Some(_) => MOST,
            None => Duration::ZERO,
        };
        let left = most.saturating_sub(began.elapsed());
        if began.elapsed() >= TURN {
            late();
        }
        if told == Net::Leaving && !left.is_zero() {
            pace.wait(AGAIN)?;
            told = hear();
            continue;
        }
        let calm = if matches!(told, Net::Quiet | Net::Awaited) { TOLD } else { UNTOLD };
        let after = |least: Duration| before.touched.map_or(0, |touched| millis(least.saturating_sub(touched.last.elapsed())));
        let mut ask = json!({
            "still": millis(calm.still),
            "least": after(calm.least),
            "most": millis(left.min(TURN)),
            "load": millis(WHOLE.saturating_sub(began.elapsed())),
        });
        if before.touched.is_some_and(|touched| touched.typed) {
            ask["typed"] = json!(after(SUGGESTED));
        }
        if let Some((from, to)) = before.alone() {
            ask["alone"] = json!([millis(from), millis(to)]);
        }
        let at = page.script(PageId::Run, "rest", ask)?;
        // A page that cannot say how it is is looked at as it is.
        if !at.is_object() {
            return Ok(Rest::default());
        }
        // What it asked for in the meantime is waited for as well.
        told = hear();
        let (still, whole) = (at["still"] == true, at["loading"] != true);
        loading |= !whole;
        let shows = loading && whole && at["quiet"].as_u64().is_some_and(|quiet| quiet >= millis(SHOWS));
        let more = told == Net::Leaving || told == Net::Awaited && !shows;
        if still && !more || began.elapsed() >= most {
            return Ok(Rest { known: still && whole && told == Net::Quiet && at["restless"] != true, ms: millis(began.elapsed()) });
        }
        pace.wait(AGAIN)?;
    }
}
