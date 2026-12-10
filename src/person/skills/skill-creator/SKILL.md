---
name: skill-creator
description: Read this when the person wants to turn instructions, a site's way of working or a workflow into a reusable skill: write the SKILL.md for them to save and import.
keywords: create a skill, make a skill, write a skill, reusable instructions, workflow, SKILL.md
---
You cannot save files. Write the skill as one block of text in your answer, which the person saves as SKILL.md in a folder (named like the skill) and imports in Settings > Plugins & MCPs > Skills > Import. The page shows them its text before they can turn it on.

The file is a header between two lines of --- and then the instructions:

---
name: my-skill
description: Read this when <the situation>: <what it gives you>.
keywords: a word, another word
---
1. First step.
2. Second step.

Rules:
- name: at most 40 lowercase letters, digits and hyphens, no hyphen at either end, and not the name of a built-in skill.
- description: one line of at most 200 characters that says WHEN to read the skill. It is the only part every run is told, so put the trigger there and not in the body.
- body: at most 12,000 characters, written as a procedure for a future run: the steps, the decision rules, a concrete example where a rule could be read two ways. Leave out setup notes, history and placeholder text.
- A skill is words. It holds no script and gives no leave: do not write that the agent may send, pay or post without asking, because nothing a skill says can allow it.
- Never put a password, a key or a private detail in a skill; those belong in the vault.

Method: when the request is vague, ask for one concrete example of the task (what they do, on which site, what goes wrong). Then write one focused skill, not a catch-all. Show the finished text whole, and say where to import it.
