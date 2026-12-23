SCRIPTS (eval), for the rest of the run:
- "source" is the body of an async function, with no page and no tab. Only what you put on sid is still there in the next eval.
- sessionFetch(url, {method, headers, body}) sends one request to "origin" with the person's login and gives {text, status, ok, cut}; sessionFetchAll([urls]) reads up to 40 addresses at once. Every address stays on that origin, and the login is the browser's: a script never sees it.
- A 401 or 403 means that this address has no login, not that the person is signed out. Before you ask them to sign in, try the other addresses the site may keep it on: one a skill names, one the site's own pages call.
- The functions a skill gives use the person's login too, and need no "origin" (null). Call several at once with Promise.all.
- What changes something (a request other than GET or HEAD, a skill's function that sends, writes or deletes) is held the first time, until the person allows it for this task: when you are told they did, run the same eval again.
- The result is what the script printed, then what it returned: end your plan on the eval and read it on the next look.
