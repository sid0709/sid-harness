//! Puts recorded looks to the decision model again and counts how often it is right, so that a model is chosen by what it does on the
//! pages these runs were on. Two questions, each with an answer that is known:
//!
//! - `pictures`: from the screenshot alone, does a field hold this value, is this box ticked, do these words stand on the screen? The map of
//!   the same look knows.
//! - `picks`: which control is to be pressed next? The driving model's own choice at that look is taken as the answer.
//!
//!     OPENROUTER_API_KEY=... cargo run --release --example replay -- pictures 150
//!
//! It sends the recorded screenshots, and for `picks` the page's text and the task, to the model named (Jev when none is). It prints counts and
//! no word of a page.

mod asked;
mod recorded;

use std::{path::PathBuf, time::Duration};

use asked::{Tally, picks, pictures};
use sid_harness::{
    conduct::{KeyClients, KeyProvider, options::Clients},
    ports::Decider,
};

/// How many looks are asked about at the same time.
const AT_ONCE: usize = 8;

fn main() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    let what = arguments.next().unwrap_or_default();
    let most: usize = arguments.next().map_or(Ok(100), |count| count.parse()).map_err(|_| "the second argument is how many looks to ask about")?;
    let model = arguments.next().unwrap_or_default();
    let folder = match arguments.next() {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(std::env::var("HOME").map_err(|error| error.to_string())?).join("Library/Application Support/SID/runs"),
    };
    let looks = recorded::looks(&folder)?;
    let questions = match what.as_str() {
        "pictures" => pictures(&looks, most),
        "picks" => picks(&looks, most),
        _ => return Err("Say what to ask: pictures or picks, then how many looks, the model and the folder of the runs.".into()),
    };
    if questions.is_empty() {
        return Err(format!("{} looks were read, and none can be asked about", looks.len()));
    }
    let yes = questions.iter().flat_map(|look| look.right.values()).filter(|right| *right == "yes").count();
    println!("{} looks of {} recorded, {} questions, {yes} of them to be answered with yes", questions.len(), looks.len(), questions.iter().map(|look| look.right.len()).sum::<usize>());
    let key = std::env::var("OPENROUTER_API_KEY").ok().filter(|key| !key.trim().is_empty()).ok_or("OPENROUTER_API_KEY is not set: nothing was asked")?;
    let decider = KeyClients::new(KeyProvider::OpenRouter, key, None).decider(&model);
    println!("{}", ask(decider.as_ref(), &questions));
    Ok(())
}

/// Every question asked, a few looks at a time.
fn ask(decider: &(dyn Decider + Send + Sync), questions: &[asked::Asked]) -> Tally {
    let mut tally = Tally::default();
    for wave in questions.chunks(AT_ONCE) {
        let answers = std::thread::scope(|scope| {
            let asking: Vec<_> = wave.iter().map(|look| scope.spawn(move || decider.decide(look.decision()))).collect();
            asking.into_iter().map(|one| one.join().map_err(|_| "it stopped".to_owned()).and_then(|answer| answer.map_err(|error| error.to_string()))).collect::<Vec<_>>()
        });
        for (look, answer) in wave.iter().zip(answers) {
            match answer {
                Ok(verdicts) => tally.add(look, &verdicts),
                Err(why) => tally.failed(&why),
            }
        }
        // The next wave does not come on the heels of one that was refused for coming too fast.
        if tally.refused_lately() {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    tally
}
