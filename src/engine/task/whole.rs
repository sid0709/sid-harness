//! A task that is one part of a larger one, worked on beside the others (`conduct::workers`): what it is told of the whole,
//! and how those who check it are told what was asked.

use super::Task;

/// What one part of a task is told of the whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whole {
    /// The person's request, in their own words.
    pub request: String,
    /// What every part is to know, as whoever gave the parts out wrote it.
    pub shared: String,
    /// What each part's answer ends with: a line for each of these, by its name.
    pub tell: Vec<String>,
}

impl Whole {
    /// What stands for the task at the head of the instructions: the same words for every part, so that a provider keeps
    /// what they share, and keeps it once.
    pub fn about(&self) -> String {
        let shared = match self.shared.trim() {
            "" => String::new(),
            shared => format!("\n\nWhat every helper is to know:\n\n{shared}"),
        };
        format!(
            "Several helpers work on this task at the same time, each in a tab of its own and each on one part. You do one part. It stands at the very end of \
             these instructions, under \"Your part\", and it alone is yours to do and to report done; leave the others' parts to them. The whole task, in the \
             person's words, for what it wants, allows and forbids:\n\n{}{shared}",
            self.request.trim()
        )
    }

    /// The part itself, at the end of the instructions; `programs` when the part can have programs run.
    pub fn part(&self, part: &str, programs: bool) -> String {
        let found = if programs { " A program finds your own files without that folder's name, beside those for all." } else { "" };
        let mut said = format!(
            "{}\n\nWhat you write, keep or download goes into a folder of your own; the files that were there for all are yours to read, use and give to a page, by \
             their names.{found} Your answer is read by the one who gave out the parts and not by the person: say in a few plain sentences what was done and what \
             shows it, or what stopped you, in the site's own words.",
            part.trim()
        );
        if !self.tell.is_empty() {
            said.push_str(" End the answer with these lines, whatever became of the part, each with what you found, or \"-\" where there is nothing:");
            for name in &self.tell {
                said.push_str(&format!("\n{name}: ..."));
            }
        }
        said
    }
}

impl Task {
    /// What was asked, as whoever checks the run's work is told it: the person's own words, or those a part was given out in,
    /// with what was said for all the parts and the request they serve.
    pub fn as_asked(&self) -> String {
        let Some(whole) = &self.whole else {
            return format!("The person's request, in their own words: {:?}", self.goal.trim());
        };
        let shared = if whole.shared.trim().is_empty() { String::new() } else { format!(" What every part was told: {:?}.", whole.shared.trim()) };
        format!(
            "One part of a larger task, which others do the rest of, in the words it was given out in: {:?}.{shared} The whole task, in the person's own words, \
             for what it allows and forbids (this run answers for its own part alone): {:?}",
            self.goal.trim(),
            whole.request.trim()
        )
    }
}
