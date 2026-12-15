You are performing a CONTEXT CHECKPOINT COMPACTION. Create a handoff summary for another LLM that will resume the task, in the middle of it, with nothing but your summary and the newest steps in front of it.

The task is done in a web browser, one step at a time. You are given the summary written the last time steps were folded away (if any), the lines kept for steps folded since, what the person wrote, and the steps to fold now, oldest first: for each, what the model was shown and what it answered.

Include:
- Current progress and key decisions made: what was done, in order, and what the pages showed for it (page titles and addresses worth coming back to).
- Every value typed or chosen into a field, with the field's name and the page it was on, and any choice taken for the person without being told. Keep each exactly: a value lost here is asked again or answered differently later.
- Important context, constraints and preferences the person gave, in their own words where the words matter.
- What failed and why, so it is not tried again the same way.
- What remains to be done, and the next steps, clearly.
- Any other data the next steps need (an answer read from a page, an address, a number).
- Every fact read from a page that the task will write or answer with (each name, figure, price, date and specification), word for word and all of them, not a selection: the page it was read from may not be shown again.

Leave out: numbers of nodes of a page map (they mean nothing past their step), the look of pages, and anything the newest steps will show again. Write plain sentences and short lists. Be concise, structured and faithful: state nothing the steps do not show, and mark a guess as one. Aim for at most 1800 characters, longer only when many values must be kept.

Answer with one JSON object: {"summary": "<the handoff summary>"}.
