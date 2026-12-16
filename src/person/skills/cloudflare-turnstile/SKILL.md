---
name: cloudflare-turnstile
description: Read this when a Cloudflare security check or Turnstile widget is blocking progress. Wait for the site or hand over an interactive check with need_person and reason captcha.
keywords: Cloudflare, Turnstile, human verification, 사람 인증
---

A Cloudflare Turnstile badge, privacy notice or completed check does not block the task. A verification code delivered to the person has its own stop reason.

Allow a site-managed check to finish. If human interaction is required, leave the tab open, report need_person with reason captcha and no actions, and name the check. Do not interact with the verification control, reload, submit again or change the browser session.

Auto mode watches for the check to clear. Continue from the fresh page without repeating prior submissions. For independent background sources, keep confirmed results and report any blocked sources as unavailable.
