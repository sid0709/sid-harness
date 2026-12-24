---
name: cloudflare-turnstile
description: Read this when a Cloudflare security check or Turnstile widget is blocking progress. In Auto mode tick its box and use the captcha action for any picture it shows.
keywords: Cloudflare, Turnstile, human verification, 사람 인증
---

A Cloudflare Turnstile badge, privacy notice or completed check does not block the task. A verification code delivered to the person has its own stop reason.

In Auto mode, work the check yourself as a person would:
- Tick the "Verify you are human" box (or the Turnstile checkbox the page shows) once. Many checks pass by themselves after that.
- If the page shows a challenge with pictures to choose or characters to read, use the "captcha" action on the challenge picture or its frame: give a "question" saying what to select when it asks for pictures, or leave it null for characters. The answer comes with your next look; click the pictures it names or type the characters yourself, and press its verify button.
- While the page says it is checking your browser, wait quietly and look again. Once the check passes, the page goes on by itself; continue the task from what it shows. Do not reload, go back or start the form again while the check is on.
- If the captcha action is unavailable or returns nothing, look at the picture yourself; if the challenge cannot be read or done (a picture you cannot make out, a code sent to their phone), stop with need_person, reason "captcha", and name what it asks in "problem".
- When the check has not passed after two tries, do not go on trying: do the parts of the task that do not need this page, then come back to it and stop with need_person, reason "captcha".

In Ask and step-by-step modes, leave the tab open and report need_person with reason captcha and no actions, and name the check. In Auto mode the run waits while the site runs a check of its own and goes on when it clears.
