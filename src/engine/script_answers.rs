//! What a script of the run returned (`Kind::Eval`), kept as evidence of what its site holds, as what a connected tool returned is
//! (`tools.rs`): the audit of each look and the check of the end of the run read it beside the page (`ask::start_audit`,
//! `gate::completion`), and an answer's lines are looked up in it (`evidence::sources`). A run of 2026-12-10 read a page of a site
//! through scripts while its tab showed the site's home page: its answer was sent back for a source the page did not hold, and the
//! check of the end, shown only the page, held it back again.

use crate::action::Kind;
use crate::observe::{ActionResult, ReadPage};
use crate::session::Session;

impl Session {
    /// Keeps what each script that ran returned: for the audit and the checker, a line each as a tool's result is kept, and for the
    /// lookup of an answer's lines, the newest `evidence::MAX_SEEN_PAGES` of them whole.
    pub(crate) fn keep_script_answers(&mut self, results: &[ActionResult]) {
        for result in results.iter().filter(|result| result.ok) {
            let (origin, place) = match self.by_id.get(&result.id).map(|action| &action.kind) {
                // Pure local computations do not corroborate their own inputs.
                Some(Kind::Eval { origin, skills, .. }) if origin.is_empty() && skills.is_empty() => continue,
                // A script of skills only is kept at the first site of its first skill.
                Some(Kind::Eval { origin, skills, .. }) if origin.is_empty() => {
                    (crate::skillset::sites(skills).into_iter().next().unwrap_or_default(), format!("with {}", crate::skillset::named(skills)))
                }
                Some(Kind::Eval { origin, .. }) => (origin.clone(), format!("at {origin}")),
                _ => continue,
            };
            let line = format!("A script {place} returned data: {}", result.detail);
            self.tool_fresh.push(line.clone());
            self.tool_evidence.push(line);
            let over = self.tool_evidence.len().saturating_sub(crate::tools::MAX_EVIDENCE);
            self.tool_evidence.drain(..over);
            self.script_answers.push(ReadPage { asked: origin.clone(), url: origin, text: result.detail.clone(), ..Default::default() });
            let over = self.script_answers.len().saturating_sub(crate::evidence::MAX_SEEN_PAGES);
            self.script_answers.drain(..over);
        }
    }
}

#[cfg(test)]
mod tests;
