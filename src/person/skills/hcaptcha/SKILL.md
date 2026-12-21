---
name: hcaptcha
description: Read this when an hCaptcha checkbox or image challenge blocks the current page. In Auto mode solve it yourself: tick the box and choose the pictures it asks for.
keywords: hCaptcha, I am human, 사람입니다, 사람 인증
---

An hCaptcha badge, privacy notice or completed check does not block the task. A verification code delivered to the person has its own stop reason.

In Auto mode, work the check yourself as a person would:
- Tick the "I am human" box (or the checkbox the page shows for it) once, then look again.
- If a picture challenge opens, read its instruction, look at the screenshot, and click every picture that matches it. Click the pictures one at a time, then press the button that submits the challenge (Verify or Submit). A new challenge may follow: solve it the same way.
- If the page asks for the characters in a picture, read them from the screenshot, type them into its field, and press the button that continues.
- Once the check passes, the page goes on by itself: look at the page and continue the task from what it shows. Do not reload, go back or start the form again while the check is on.
- If the challenge cannot be read or done (an audio challenge, a code sent to their phone, a picture you cannot make out), stop with need_person, reason "captcha", and name what it asks in "problem".

In Ask and step-by-step modes, leave the tab open and report need_person with reason captcha and no actions, and name the check. In Auto mode the run waits while the site runs a check of its own and goes on when it clears.
