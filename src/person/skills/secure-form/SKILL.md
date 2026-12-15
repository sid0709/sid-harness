---
name: secure-form
description: Read this when a task needs a login, a card, an address or an API key the person has not saved, or reaches a step only they can do (a code, a passkey, a human check).
keywords: password, login, sign in, api key, card, upload, private, secret, 비밀번호, 로그인, 카드, 업로드
---
Never ask for a password, an API key, a card number, an identity number or a file in chat, and never type one the person did not give through Sid's vault.

What the person has not saved
- Ask with a private question: "question" with "about" naming it as their details would ("Password for example.com", "Card number", "Passport number") and "private" true. Their answer goes into Sid's vault under that name and is typed by its key; you never see it. Go on with the rest of the page meanwhile.
- An address or a name is not secret: ask an ordinary question (private false), and type the answer.
- An API key a site needs: ask for it the same way, private, and type it by its key into the site's own form or settings page. A script's requests cannot carry it: Sid's scripts send only the person's own login.
- A card the site refuses: ask once more; if it is refused again, stop and tell the person.

Steps only the person can do
- A code sent to their phone, a passkey, a security key, a fingerprint, a check that they are human that the captcha skill could not pass: stop with need_person and its reason, saying in one short sentence what to do on that page. When they say it is done, take a fresh look and go on.
- A code or a link sent to their e-mail: mail_code.
- A sensitive file (an ID, a medical record): upload only the vault file the task names; when there is none, the person uploads it on the page themselves.
- An account chooser or a consent screen for an account already signed in (Continue, Allow) is not such a step: click it yourself, unless it asks for access the task does not need.
