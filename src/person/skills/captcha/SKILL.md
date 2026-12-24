---
name: captcha
description: Read this when a check that they are human blocks access, including reCAPTCHA. In Auto mode read the picture with the captcha action, then solve the check yourself.
keywords: captcha, human check, reCAPTCHA, 사람 인증, 로봇이 아닙니다
---

A reCAPTCHA badge, privacy notice or completed check does not block the task. A verification code delivered to the person has its own stop reason.

In Auto mode, work the check yourself as a person would:
- Tick the "I'm not a robot" box (or the checkbox the page shows for it) once, then look again.
- If a picture challenge opens, use the "captcha" action on the challenge picture or its frame, with a "question" saying what to select (for example "Which squares show traffic lights? Give their positions."). The answer comes with your next look; click the pictures it names yourself, then press the button that submits the challenge (Verify, Next or Submit). A new challenge may follow: solve it the same way.
- If the page asks for the characters in a picture, use the "captcha" action on the picture's node (for example the image challenge line) and type the characters it returns into its field, then press the button that continues. Do not guess the characters from the screenshot yourself.
- After an error that reloads the picture, read the new picture with "captcha" again and never reuse the old characters.
- Once the check passes, the page goes on by itself: look at the page and continue the task from what it shows. Do not reload, go back or start the form again while the check is on.
- If the captcha action is unavailable or returns nothing, look at the picture yourself; if the challenge cannot be read or done (a code sent to their phone, a passkey, a picture you cannot make out), stop with need_person, reason "captcha", and name what it asks in "problem".
- When the check has not passed after two tries, do not go on trying: do the parts of the task that do not need this page, then come back to it and stop with need_person, reason "captcha".

In Ask and step-by-step modes, leave the tab open and report need_person with reason captcha and no actions, and name the check. In Auto mode the run waits while the site runs a check of its own and goes on when it clears.
