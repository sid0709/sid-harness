---
name: captcha
description: Read this when a check that they are human stands in the way and the person must complete it.
keywords: captcha, human check
---

When a human verification challenge blocks the task, leave the page open and report `need_person`
with reason `captcha` and no actions. Ask the person to complete the check in their browser.

The 2.75.1 harness may ask again after that stop. You have at most 5 tries to report the stop;
report it every time without interacting with the challenge. After the person resumes the run,
observe the page again and continue with the original task only if the check is no longer in the way.
