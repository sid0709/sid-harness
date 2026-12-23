---
name: skill-creator
description: To turn instructions or a way of working into a skill the person can keep.
keywords: create a skill, make a skill, write a skill, reusable instructions, workflow, SKILL.md
---
Write the skill as a file named SKILL.md with the files tool (with none, as one block of text in your answer, for the person to save), which they import in Settings > Plugins & MCPs > Skills > Import. The page shows them its text before they can turn it on.

The file is a header between two lines of --- and then the instructions:

---
name: my-skill
description: When <the situation>: <what it gives you>.
keywords: a word, another word
---
1. First step.
2. Second step.

Rules:
- name: at most 40 lowercase letters, digits and hyphens, no hyphen at either end, and not the name of a built-in skill.
- description: one line of at most 200 characters that says WHEN to read the skill. It is the only part every run is told, so put the trigger there and not in the body.
- body: at most 12,000 characters, written as a procedure for a future run: the steps and the rules to decide by, said for every such case and not for the one at hand. Leave out setup notes, history and placeholder text.
- A skill is words. It holds no script and gives no leave: do not write that the agent may send, pay or post without asking, because nothing a skill says can allow it.
- Never put a password, a key or a private detail in a skill; those belong in the vault.

Method: when the request is vague, ask for one concrete example of the task (what they do, on which site, what goes wrong). Then write one focused skill, not a catch-all. Show the finished text whole, and say where to import it.
