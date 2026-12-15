---
name: google-accounts
description: Read this before using any Google app (Gmail, Docs, Sheets, Drive, Calendar, contacts) when more than one Google account may be signed in: list them and pick the right uid.
keywords: google, account, accounts, gmail, docs, sheets, drive, work, personal, switch account, authuser, uid, 구글
---
List the Google accounts signed in to Sid with an eval that calls this skill. It needs no origin and opens no tab: Sid asks Google with the browser's own login, and you see names and addresses, never a cookie.

```js
await googleAccounts.print();                  // one line each: "uid N: Name <email>"
const accounts = await googleAccounts.list();  // [{accountId, name, email, profileImageUrl, needsSignIn?}]
```

- `accountId` is the account's uid: the N of /u/N/ in its Google addresses (mail.google.com/mail/u/1/, docs.google.com/document/u/1/d/...) and the first argument of every gmail, googleDocs, googleSheets and googlePeople function. The first account is the default one.
- An empty list means no Google account is signed in to this profile: say so, and ask the person to sign in to Google in Sid (the Google skills' functions also make the run ask them). Never sign in for them, and do not open Google's pages to check.
- `needsSignIn: true`: Google wants that account signed in again; its uid may answer nothing until the person does.
- Choose the account the task is about: "my work mail" is the work address. Use what the person said, the addresses' domains, and what you know of them; ask only when the choice matters and nothing settles it.
- When something is "not found", asks for access, or is empty when it should not be, try the other uids (Promise.all over them) before you decide it is missing. The same thread or document has a different address, and a Gmail thread a different threadId, in each account.
- Never add an account, sign out of one, or switch the browser's default account.
