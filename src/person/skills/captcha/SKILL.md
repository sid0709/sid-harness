---
name: captcha
description: Read this when a check that they are human blocks access, including reCAPTCHA. Wait for the site or hand over an interactive check with need_person and reason captcha.
keywords: captcha, human check, reCAPTCHA, 사람 인증, 로봇이 아닙니다
---

A reCAPTCHA badge, privacy notice or completed check does not block the task. A verification code delivered to the person has its own stop reason.

Allow a site-managed check to finish. If human interaction is required, leave the tab open, report need_person with reason captcha and no actions, and name the check. Do not interact with the verification control, reload, submit again or change the browser session.

Auto mode watches for the check to clear. Continue from the fresh page without repeating prior submissions. For independent background sources, keep confirmed results and report any blocked sources as unavailable.
