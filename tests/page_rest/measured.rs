//! How long after an action a look reads the page, and how often that came before what the action brings: printed, for a comparison
//! by hand.

use super::*;

/// The middle of the times, in milliseconds.
fn middle(mut times: Vec<Duration>) -> u128 {
    times.sort();
    times[times.len() / 2].as_millis()
}

/// `TRIES` times each kind of answer, each on a page of its own; `PACE` is how long a browser inside an app takes for an answer, in
/// milliseconds.
#[test]
#[ignore = "it prints a table: run it by name with --ignored --nocapture"]
fn measured() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(or);
    let (tries, pace) = (number("TRIES", 10), ms(number("PACE", 10)));
    let mut cases: Vec<(&str, &Does, &str, bool)> = ANSWERS.iter().map(|(does, brings)| ("", does, *brings, true)).collect();
    let (close, next, count) = (Clicks("Close offer"), Clicks("Next page"), Clicks("Count"));
    cases.extend([("", &close, "Ten percent off", false), ("", &next, "Here at last", true)]);
    cases.extend(["?does=polls", "?does=waits", "?does=moves", "?does=grows"].map(|does| (does, &count, "One counted", true)));
    let next_case = Mutex::new(cases.iter().enumerate());
    let rows: Mutex<Vec<(usize, String)>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let Some((at, &(does, act, words, there))) = next_case.lock().unwrap().next() else { return };
                let (mut times, mut right, mut asked) = (Vec::new(), 0, 0);
                for _ in 0..tries {
                    let mut desk = Desk::through(&format!("{DESK}{does}"), |browser| browser.answering_in(pace));
                    desk.does(ms(1500), act);
                    let (seen, took, calls) = desk.timed();
                    times.push(took);
                    asked += calls;
                    right += u64::from(shows(&seen, words) == there);
                }
                let row = format!("{does:<12} {words:<30} {:>5} ms  {right:>2}/{tries}  {:>4.1} calls", middle(times), asked as f64 / tries as f64);
                rows.lock().unwrap().push((at, row));
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort();
    println!("{}", rows.into_iter().map(|(_, row)| row).collect::<Vec<_>>().join("\n"));
}
