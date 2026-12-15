---
name: password-manager
description: Read this for a sign-in, a sign-up, a two-step code, or a card or address on a checkout: how Sid's vault fills them without you seeing a secret.
keywords: login, log in, sign in, sign up, signup, password, 2fa, mfa, one-time code, verification code, checkout, payment, card, 로그인, 회원가입, 결제
---
Sid's vault holds the person's saved sign-ins and private details. You never see a secret: the harness types it by its key.

Signing in
- When your look names a saved sign-in for the site, type its user name as text and its password with "vault" set to the key the look gives: the harness types it only into a password box of that site. Choose the sign-in that matches the site and the account the task is about; ask only when two fit and nothing settles it.
- "Continue with Google" (or another account) when the person signs in that way: the vault lists such accounts. Choose the account in the window that opens.
- No saved sign-in fits: the secure-form skill.
- A passkey, a security key, a fingerprint or a code sent to the person's phone is the person's own hand: stop with need_person and that reason. A code or a link sent to their e-mail: mail_code.
- The person's other password manager (1Password, Bitwarden and the like): the password-managers skill.

Signing up
- Use the e-mail and the name the person already uses (their details). A new password: Sid makes none for you, and you never invent one. Ask the person with a private question ("Password for <site>"); their answer is kept in the vault under that name and typed by its key, here and in later runs.
- After the sign-up, say in your answer which account was made, with which e-mail.

Checkout and forms
- A card number, its expiry, its code, an identity or account number: a private detail of the vault, typed by its key. When the vault has none, ask with a private question; never guess one, never type one the person did not give.
- A billing name or address: the person's details, typed as text.
- Paying is the person's to allow: the gate stops at Pay.

Not here: generating a password, keeping a new password or an API key the site shows, setting up an authenticator (a QR code to scan) and typing its codes. Tell the person what the site shows and that they keep it themselves; never read a QR code or a setup key aloud, and never type a code you got another way.
