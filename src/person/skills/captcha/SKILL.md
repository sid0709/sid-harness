---
name: captcha
description: Read this when a check that they are human blocks access, including reCAPTCHA. In Auto mode solve it yourself: tick the box and choose the pictures or characters it asks for.
keywords: captcha, human check, reCAPTCHA, 사람 인증, 로봇이 아닙니다
---

A reCAPTCHA badge, privacy notice or completed check does not block the task. A verification code delivered to the person has its own stop reason.

In Auto mode, work the check yourself as a person would:
- Tick the "I'm not a robot" box (or the checkbox the page shows for it) once, then look again.
- If a picture challenge opens, read its instruction above the pictures, look at the screenshot, and click every picture that matches it. Click the pictures one at a time, then press the button that submits the challenge (Verify, Next or Submit). A new challenge may follow: solve it the same way.
- If the page asks for the characters in a picture, read them from the screenshot, type them into its field, and press the button that continues.
- Once the check passes, the page goes on by itself: look at the page and continue the task from what it shows. Do not reload, go back or start the form again while the check is on.
- If the challenge cannot be read or done (a code sent to their phone, a passkey, a picture you cannot make out), stop with need_person, reason "captcha", and name what it asks in "problem".

In Ask and step-by-step modes, leave the tab open and report need_person with reason captcha and no actions, and name the check. In Auto mode the run waits while the site runs a check of its own and goes on when it clears.
