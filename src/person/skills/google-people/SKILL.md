---
name: google-people
description: To find whose an e-mail address is (name, photo), or what somebody's address is, as the person's Google account knows it.
keywords: google contacts, contact lookup, who is, whose email, name of
---
Use the `googlePeople` functions in an eval (no origin needed). They ask Google's people lookup with the person's own Google session in Sid, from a Google page Sid keeps out of sight: no tab, no cookie seen.

```js
await googleAccounts.print();                                  // pick the account whose contacts matter
const contact = await googlePeople.lookup(0, "person@example.com");
// {email, fullName?, firstName?, lastName?, imageUrl?}, or undefined when no one Google knows has it
const many = await googlePeople.lookupAll(0, ["a@example.com", "b@example.com"]);   // the ones found; misses left out
```

- The first argument is the uid of googleAccounts.list. A work account knows its colleagues; a personal one its contacts.
- undefined is an answer: Google knows no one with that address for that account. An error (not signed in, refused) is not: say what failed, and never take it as "no such person".
- The other way round, an address for a name, is not here: the person's mail has it. `await gmail.search("from:Ana Kim")` (gmail skill) gives the address they write from; when two people fit, say both and ask.
- Use it to put names to addresses (a mail's participants, a calendar's guests); never to look up people the task is not about.
