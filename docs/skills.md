# The skill set: Aside's skills in the harness

(Written 2026-12-14 for the owner, from Aside's skill set as it is kept in Notion, "Aside's Skill Set": 25 built-in skills,
9 system skills and 3 password-manager skills. English, like the other docs; the owner reads Korean.)

## 1. In one page

An agent that works with the person's signed-in browser session alone: it reads their Gmail, Notion, Slack, X, YouTube,
Google Docs and Sheets by calling each site's own endpoints with the login the browser already holds, as Aside does, and
opens no tab for it.

- **A skill is a text and, for a site, functions.** The text (`src/person/skills/<name>/SKILL.md`) is what the model reads
  when it asks for the skill: how to call the functions, and the rules. The functions (`src/skillset/`) are the harness's
  own code. A session script (`eval`) calls them as globals, with Aside's names: `await googleAccounts.print()`,
  `await gmail.getInbox(0)`, `const client = await slack.getClient()`.
- **Nothing of the session reaches the model or the harness.** Each function's requests go through the platform: with no
  page and the profile's cookies (`Page::session_fetch`), or from a page of the site that the platform keeps out of sight
  (`Page::site_page`), where what the site's pages hold for their requests (Slack's token in its storage, X's CSRF cookie,
  Google's `SAPISID`) is read and used, and only what the function returns comes back. Anything shaped like a token is
  taken out of what a page returns.
- **Each skill says which sites it calls** (`SiteSkill::sites`). A request to any other is refused before it is sent, and a
  scheduled run's gate holds a script to every site its skills reach.
- **Each skill says which pages it reads with no tab** (`SiteSkill::pages`: `mail.google.com`, `docs.google.com/document`,
  `*.slack.com`). A run whose request is about one of them, with that skill on, does not begin on it: the intake leaves the
  start empty and tells the run first to use the skill's functions (`start/intake/skills.rs`), as it does for a site a
  connected tool reaches (`Tool::reaches`); a scheduled run starts on the first of its own sites that no such skill reads
  (`conduct/unattended.rs`). The sheet a request is read into is told of the skills that are on and names those it needs
  (`Sheet::skills`), so that "send a mail to Bo" finds its skill with no word of the service; the decision model is asked the
  same beside the route (`route::Routing::services`), since the sheet left the skill out of three of fourteen requests about
  the calendar on 2026-12-28 and the runs went to its pages. Their texts come with the
  first look (`Task::skills_first`). A run of 2026-12-14 asked for the "most recent gmails" and began on Gmail
  before its first step. No page that a web search found is opened for such a run either (`intake::by_skill`), neither to
  begin on nor to check the search's draft on: runs of 2026-12-28 asked what a video says went to another site's page
  about it, and to the video's own. The rule names no site: the pages are each skill's own to declare, and a test fails when a skill's
  host is named in the agent's logic (`no_skill_site_in_the_agents_logic`). A request names a skill in the plural too
  ("gmails", "docs"), so the skill's text comes with the first look.
- **No login is the person's to fix, and the run asks at once.** Each skill says where the person signs in to its site
  (`SiteSkill::sign_in`). A function that finds the site showing no login says so in words the run hears
  (`skillset/sign_in.rs`, `[signed out: <name>]`; a page script answers `{signedOut}`, a prelude calls
  `<global>.__signedOut`). The run then asks no model what to do. With someone there, it opens that sign-in page in a
  tab of its own and waits on it for their hand, as for any sign-in, then goes on in the same session once the page moved
  on or they wrote (`engine/run/sign_in.rs`). With no one there it ends asking for the sign-in. Each skill is asked
  once in a run; one still signed out after that is the model's to report. A run of 2026-12-15 lost two Notion pages
  and a minute checking what the skill had already said. On the same grounds a request about a site a skill reads gets
  the skill's way in alone: the sheet's page steps and stages are left out, as on the tool route.
- **Reading goes at once; changing waits for the person.** A function that changes something calls `Ctx::change()`
  first. Without the person's leave for that skill in this task, the script is held there (`repl::skill_held`) and the
  person is asked once ("Sid will post, reply, … on X as you, through the X (Twitter) skill and without opening the site.
  Allow this for this task?"), under the grant `skill:<name>`; a yes gives the evals after it the leave, a no is kept and
  told. In auto mode the person is asked nothing and the change goes ahead, as Sid's other actions that cannot be taken
  back do. In Read only nothing is changed. A script's own `sessionFetch` keeps the rule it had: a request other than GET
  or HEAD waits for the leave of its origin (`session:<origin>`).
- **Each skill says how Settings > Connected Apps lists it** (`SiteSkill::app`, `skillset/app.rs`): its name there, a
  line, Google's group or the other sites', its icon's page, the cookies whose presence shows Sid holds a login, and the
  call that names who is signed in with no page (Google's list of accounts, Notion's workspaces). `connect::check` asks
  the platform (`connect::Port`) for those cookies' names only, never a value, and makes the calls; `connect` draws the
  page and says what its buttons do: sign in in a tab until it moves on, or turn the skill on or off where the platform
  keeps the person's choice (the app's `docs/connected-apps.md`).
- **A skill the person turned off is not given to a script** (`Kind::Eval::skills` holds those its source calls that are
  on); its global says it is off.

- **Servers of the catalog are taken at their word, others are not** (`conduct/toolbox`, the app's
  `docs/connected-apps.md` §7.3). A tool of a catalog app's server that the server marks read-only (and not
  destructive) is called unasked, as a skill's reads are; one that changes something is asked about once a task; an app
  marked to ask each time (one that moves money) is asked about each call, and so is every tool of a server the person
  added by its address. The router reads a line for each server, and a run with more servers' tools than a prompt holds
  well is given those of the servers its request names.

## 2. The port

The page port (`src/browse/port.rs`) has two asks for the skills:

| Ask | What the platform does | Mac (CEF) | iPhone (WKWebView) | Test browser (Playwright) |
|---|---|---|---|---|
| `session_fetch` | A request with no page, over its own network, with the profile's cookies for the address; the status and the text come back | A CEF URL request in the run's tab's request context (`engine-cef/src/session_fetch.rs`) | Made from a page of the request's own site, out of sight, with `credentials: 'include'` (`mobile-bridge/src/agent/page/site.rs`) | Answered from the test's fixtures only |
| `site_page` | Opens `origin` + `path` out of sight in the run's tab's storage, once a run for each address (each account's `/mail/u/N/` is a page of its own), and runs a function of the harness's there in a world of its own; what it returned comes back | A hidden browser per address (`desktop/src/sidebar/agent/site_pages.rs`), the function in an isolated world (`browser/site_page.rs`, `PageRequest::Function`) | A web view per address with the tab's data store, the function in the agent's content world (`AgentPage.sitePage`) | A page per address in an isolated world, the site made of fixtures |

The default of `site_page` says the platform has none, so a platform that has not written it still builds; the skills
that need it then say to use the site's own pages.

## 3. Every skill

"Functions" are called from an eval; "text" is a skill the model reads and follows with Sid's own actions and tools.

| Aside's skill | Sid's skill | How | What it calls | What waits for the person |
|---|---|---|---|---|
| Google Accounts | `google-accounts` | functions: `list`, `print` | `accounts.google.com/ListAccounts` with no page, sent as Chromium sends it (a POST with Google's origin, `laf=b64bin`) and its binary answer read as Chromium reads it (`ListAccountsResponse`); `print` says so and goes on with uid 0 when Google refuses | nothing |
| Google Gmail | `gmail` | functions: `search`, `getInbox`, `read`, `getThread`, `saveFile`, `saveDraft`, `send`, `reply`, `forward`, `change`, `composeUrl`, `threadUrl` | Gmail's own page of the account out of sight (`mail.google.com/mail/u/N/`): its list for a search (`#search/…`), its rows found by Gmail's class and by each thread's link (`data-thread-id`). `read` gives whole mails as text from the threads' print views (`?ik=…&view=pt&permthid=…`, GET, no page; `gmail/read.rs`). It was a script in the skill's text for the model to copy, until a run of 2026-12-28 copied one sign of it wrong and read the mail in a tab: what a model has to copy is kept to a call. A list it cannot read is an error that counts what the page held, never an empty inbox. A draft is kept and a message sent through Gmail's own compose page out of sight (`gmail_compose.js`): what stands in each field is checked against what was asked for, Send is pressed once, and it counts as done only when Gmail's list shows a message that was not there before. An answer is written into the box Gmail opens under the conversation, reached from its row on the list's page (`gmail/answer.rs`), and counts as done when the print view shows it; a draft is told by the longer word before its people. A draft that stands there is not written over unless that is asked for, and the message's own words are compared whole before it is kept or sent: two answers of one run had gone out as one mail (2026-12-28). Files of the chat go in through Gmail's file field. `change` ticks the rows and presses the toolbar's numbered buttons without opening a thread, which would mark it read, and Gmail's search proves the result. Gmail's documented service takes no browser login (2026-12-28) | `saveDraft`, `send`, `reply`, `forward`, `change` (one leave for the task) |
| Google Docs | `google-docs` | functions: `parseUrl`, `getDocumentText`, `getDocumentHTML`, `create`, `edit`, `editUrl` | Reading: `docs.google.com/document/(u/N/)d/<id>/export?format=txt\|html` (GET, no page); a refusal is read against Google's list of accounts, and no login (or one Google wants again) is a sign-in the run asks for. `create`: Drive's service (`clients6.google.com/upload/drive/v2internal/files?convert=true`) makes the document of Markdown, so its headings, lists and tables are Docs' own. `edit`: Docs' own editor out of sight (`google_docs/editor.js`), worked by keys and pastes, since Google's documented Docs service takes no browser session (tried 2026-12-28). Its page is a canvas: the text and the place of the caret are read from what the editor copies; words are selected and compared before they are changed, the whole text is compared after each change, and when it is not what it should be everything is undone (all the changes of a call, or none). Blocks are given the looks of the document (`google_docs/looks.rs`), words keep those of the words they replace. Both are said to be done when a fresh export shows them | `create` and `edit` (one leave for the task); pictures, comments and page layout are the tab's |
| Google Sheets | `google-sheets` | functions: `create`, `writeRange`, `append`, `addSheet`, `renameSheet`, `parseUrl`, `getSpreadsheetInfo`, `readSheet`, `readAllSheets`, `readCell`, `editUrl` | Names come from `docs.google.com/spreadsheets/…/htmlview`, sizes from `htmlview/sheet`, values from `…/export?format=csv&gid=` (GET, no page); a refusal is read against Google's list of accounts, as for Docs. Writes go through the editor out of sight (`google_sheets/editor.js`, `tabs.js`), pasted in one go and read back. Google's documented Sheets service takes no browser session (2026-12-28) | every write (one leave for the task); formulas, formats, and taking away rows or sheets are the tab's |
| Google Calendar (new, 2026-12-17) | `google-calendar` | functions: `events`, `event`, `calendars`, `createEvent`, `updateEvent`, `deleteEvent`, `createUrl` | The service Google documents, Calendar API v3, at `clients6.google.com/calendar/v3`, which takes the browser's session (`google_service.rs`): events with their times, place, guests and notes, and events made, changed and deleted, each read again before it is said to be done. An event's id is made from what was asked for, so that a call made twice adds one event. Times are in the computer's zone, which the page names. When the service cannot be asked, `events` reads the agenda Calendar serves for embedding a calendar (`calendar.google.com/calendar/htmlembed?src=<calendar>&mode=AGENDA&…`, GET, no page); a calendar the account may not see is a 404 | `createEvent`, `updateEvent`, `deleteEvent` (one leave for the task; Google writes to the guests); `createUrl` sends nothing: it is Calendar's own editor filled in, for a person who saves the event themselves |
| Google Drive (new, 2026-12-17) | `google-drive` | functions: `search`, `listFolder`, `myDrive`, `recent`, `info`, `createFolder`, `move`, `rename`, `copy`, `trash`, `restore`, `share`, `unshare`, `upload`, `download` | Lists: `drive.google.com/drive/u/N/` + `folders/<id>`, `my-drive`, `recent` (GET, no page), the list each page holds for its first view (`window['_DRIVE_ivd']`). The rest is asked of `clients6.google.com/drive/v2internal` (`google_service.rs`: from a page of Drive's out of sight that makes `SAPISIDHASH` from the session's cookie, with the web app's key, looked up anew in Drive's page when Google takes it no more); a search in the words of Drive's search box (`google_drive/query.rs`), whose empty answer says what was looked through, since a run had asked the same six ways (2026-12-28). Uploads go to `/upload/drive/v2internal`; a download goes through the browser, for that service gives a page no bytes. Each change is read again. A file is read with the skill of its kind | every change (one leave for the task); deleting for good, emptying the bin and giving a file away are not done |
| Google Slides (new, 2026-12-17) | `google-slides` | functions: `parseUrl`, `getSlides`, `getPresentationText`, `create`, `edit`, `editUrl` | Reads: `docs.google.com/presentation/(u/N/)d/<id>/htmlpresent` and `/export/txt` (GET, no page). `create`: a .pptx of the harness's own (`work/deck.rs`) through Drive's upload with `convert=true`. `edit`: Slides' own editor out of sight (`google_slides/editor.js`), found by and checked against the record it hands out on a copy; all the changes of a call or none, saved when its `/save` answers 200 | `create` and `edit` (one leave for the task); pictures, charts, themes, and a table in a presentation that is there are the tab's |
| Google People | `google-people` | functions: `lookup`, `lookupAll` | A page of `photos.google.com` out of sight, which makes `SAPISIDHASH` from the session's cookie and asks `people-pa.clients6.google.com/v2/people/lookup` with the Photos web app's key | nothing |
| Youtube | `youtube` | functions: `search`, `getMetadata`, `listTranscriptLanguages`, `getTranscript`, `getComments` | `www.youtube.com/results` and `/watch` (the data the pages set), `/youtubei/v1/next` (comments) and `/youtubei/v1/get_panel` (the panel that shows a transcript, asked for the caption track by its name) with the web app's context, then the caption track itself | nothing |
| Slack | `slack` | functions: `listWorkspaces`, `getClient` → any Web API method by name, `apiCall` | A page of `app.slack.com` out of sight: the workspaces in its storage (`localConfig_v2`), and `https://<workspace>.slack.com/api/<method>` with the workspace's token, made in the page | every method that is not a read (post, update, delete, react, join, mark, …); `auth.revoke`, `api.test` and `admin.*`, `apps.*`, `oauth.*`, `rtm.*`, `migration.*` are never called |
| X (Twitter) | `x-twitter` | functions: `getMe`, `getUser`, `getTweet`, `getTweetThread`, `getTimeline`, `search`, `getUserTweets`, `getBookmarks`, `getDmInbox`, `getDmConversation`, `getNotifications`, and the changes below | A page of `x.com` out of sight: `/i/api/graphql/<id>/<operation>` (ids from X's own bundle at `abs.twimg.com`, kept six hours, read again after a refusal), `/i/api/1.1/…`, `/i/api/2/notifications`, with the CSRF token X's scripts read from its cookie | `tweet`, `reply`, `deleteTweet`, `like`, `unlike`, `retweet`, `unretweet`, `bookmark`, `unbookmark`, `follow`, `unfollow`, `block`, `unblock`, `mute`, `unmute`, `sendDm` |
| Notion | `notion` | functions: `listAccounts`, `getClient`, `search`, `getPage`, `queryDatabase`, `createPage`, `appendMarkdown`, `edit`, `setTitle`, `createDatabase`, `addRow`, `setRow`, `trash`, `restore`, `comment`, on `notion` itself and on a workspace's client | `app.notion.com` or `www.notion.so` `/api/v3/<call>` (POST, no page, the `token_v2` cookie). A write is one `saveTransactions`, read again with `syncRecordValues`; what a block holds goes as `updateBlockPropertyValue` and a column as `updateCollectionPropertySchema`, the only forms Notion takes since 2026-12. `edit` makes all its changes or none | `saveTransactions` and any call that is not a known read; sharing, moving a page, files and a database's views are the tab's |
| Google Search | `google-search` | function: `search` | `www.google.com/search?udm=14` for the plain web results, `tbm=nws` for the news, the full page when Google's own answer is asked for (GET, no page), with Google's filters; the same page out of sight when the request alone gives nothing. A human check is said and left alone. A run whose sheet would start on Google's results begins with this function in place of that page | nothing |
| Image Search | `image-search` | function: `search` | `www.google.com/search?udm=2` with Google's filters (GET, no page), read from the data the page holds | nothing |
| Chrome MV3 APIs | `browser-tabs` | text, with the tools a run has | the history and bookmark tools (`Browser · history`, `Browser · bookmarks`, `Browser · add a bookmark`) and the tab actions | adding a bookmark (asked as a tool that writes) |
| DOCX, PDF, PPTX, XLSX | `docx`, `pdf`, `pptx`, `xlsx` | text, with the files tool (`src/work/`), whose calls a script may make as well (`files.write`, `files.convert`, …), so that a file is made and handed to a skill in one go | A web page becomes a .docx or a PDF, Markdown slides a .pptx (`work/deck.rs`), a table a .xlsx with its formulas and what they come to (`work/sheets/formula.rs`: only what reckons inside the workbook is a formula), all made by the harness, so that no program of the computer's is needed; `read_document`, upload. A file that has a look to keep is changed by a program where the computer has a Python with the library, else in a web editor in a tab | the page's gates |
| Password Manager (Aside Vault) | `password-manager` | text | saved sign-ins and private details typed by their key; a missing one asked as a private detail | Pay (the gate) |
| 1Password, Bitwarden, Dashlane, LastPass, NordPass, Proton Pass | `password-managers` | text | the extension's menu over the page, from the screenshot | a locked one is the person's to unlock |
| Secure Form | `secure-form` | text | private questions kept in the vault, `need_person` for what only the person can do, `mail_code` | — |
| Onboarding | `onboarding` | text | the history and bookmark tools, `googleAccounts.list` | nothing is sent on a first run |
| Human verification (reCAPTCHA) | `captcha` | visible check or reported stop | human handoff | waits once and keeps the current tab |
| hCaptcha | `hcaptcha` | visible checkbox or challenge | human handoff | Auto resumes on verified progress |
| Cloudflare Turnstile | `cloudflare-turnstile` | site-managed or interactive check | wait or human handoff | blocked background sources are skipped |
| Draft Preview | `draft-preview` | text (as before) | — | sending is the person's |
| Image Generation | `image-generation` | text and the drawing route (`mission::picture`) | the person's image model | — |
| Skill Creator | `skill-creator` | text (as before) | — | — |
| Visual Browse | `visual-browse` | text (as before) | coordinate actions | — |
| Visualize | `visualize` | text (as before) | — | — |
| Aside | `sid-settings` | text | What Sid is and can do, and where its settings are. The answers in words read the same text (`mission/talk.rs`), with the services of the skills that are on in each one's own words (`App::summary`): asked what it was, Sid had said that its notes held nothing of it (2026-12-28). In short it stands at the head of every run's instruction, of the sheet and of the questions (`llm/prompts/shared/sid.md`), so that a request that says "Sid", or names an event or a document with no place, is not taken to the web | the agent changes no setting |
| Messages | `messages` | text (as before) | a messaging site signed in in a tab | sending |
| KakaoTalk, Computer Use, Channel, Sub-profiles, Apple Passwords | — | not done (§4) | — | — |

## 4. What could not be done, and why

- **Native apps: Computer Use, Messages.app, KakaoTalk, Apple Passwords.** Aside reaches them through a helper of its own on
  macOS (accessibility control, Full Disk Access to the apps' databases, the Passwords app with Touch ID). They are outside
  the browser and its session, so neither the harness nor the page port can reach them; each would be desktop platform
  work of its own. The `messages` text keeps Sid's way: a messaging site in a tab.
- **Channel.** Aside's tasks can start from a Slack, Discord or Telegram bot; Sid has no bot connections to act through.
- **Sub-profiles.** A second cookie jar for a task needs the platform to open a run's tab in a container of its own. The
  desktop has containers; the page port has no such tab action yet.
- **Aside's own settings, sessions and routines.** Sid's settings are the person's to change: `sid-settings` points to them.
- **The file skills' code.** Aside runs python-docx, openpyxl, python-pptx and its PDF tools on the computer. Sid makes such
  files itself, and runs a program only where the computer has a Python: charts, pictures on slides and a template of the
  person's need one with the library, or a web editor in a tab.
- **What Aside does in a tab it opens**: Google Sheets' notes, Google Docs' and Slides' comments and pictures, uploading files
  to Slack or X. In Sid the run does these with its own page actions in a tab (the texts say how), or they are not done.
- **The vault's own API**: making a password, keeping a new secret the site shows, setting up an authenticator and typing its
  codes. The vault gives the run no such calls; the text says so and never works around it.
- **YouTube transcripts that YouTube keeps to its own player.** The skill asks for the panel YouTube's own page shows a
  transcript in, as that page does (`get_panel`; the call before it, `get_transcript`, is refused since 2026). When YouTube
  refuses that too, the skill says so and points to the page's "Show transcript". It does not pretend to be another client.
- **Checked on live sites: once, and it failed.** The endpoints were written from the shapes these sites answer in (a public
  YouTube watch page and Chromium's own ListAccounts request and reader were read on 2026-12-14) and tested on sites made
  of answers and in real Chromium on fixtures. The owner's first run on the Mac (1.63.0, 2026-12-14) showed three faults,
  fixed since: the run began on Gmail before its first step (now `SiteSkill::pages`), Google answered the list of accounts
  HTTP 400 (it was a GET; it is now Chromium's POST), and Gmail's list came back empty from the page out of sight (its rows
  are now found by their thread links too, uid 1 has a page of its own, and an unread list is an error with counts). The
  next runs on the Mac are the check; a function that fails says why and points to the site's pages. On 2026-12-15
  (1.64.1) Gmail was read with no tab: no start page, one script of 14 s, done in three steps. A Notion run found no
  Notion login in Sid; the run now asks for the sign-in at once.

- **Calendar's agenda, Drive and Slides (2026-12-17)** were written from what Google serves without a login: a public presentation's
  text export, a public calendar's agenda (and the 404 for a calendar not shared), and a public folder's page with its
  `_DRIVE_ivd`. What only a login shows (an account's own calendar, My Drive, the recent files, a search) is the owner's
  runs to check: a function that finds no list says so and gives the page to read in a tab.

## 5. Tests

- Each skill's functions, on a site made of answers (`src/skillset/testing.rs`): what goes where, the shapes given back, the
  errors, and a change held without leave and sent with it.
- The approval path in the engine (`engine/session_writes/tests.rs`): a held skill is asked once, a yes gives the next eval
  its leave, a skill that is off is not given, auto mode allows.
- The page scripts in real Chromium (`tests/skill_pages.rs`): Gmail's list and print view, Slack's token kept in its page and
  taken out of the answer, X's CSRF header and bundle ids, Google's `SAPISIDHASH` made in the page; no site of the network is
  reached.
- In the app: the scheduled run's gate on a script's skills' sites, the site page's waits, engine-cef's function request, and
  the iPhone bridge's site page and session request.
