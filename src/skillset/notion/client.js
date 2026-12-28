// The Notion skill's client (`notion.rs`), run once its functions are bound: every call goes through `notion.__call`, which
// sends it with the person's login and holds a write for their leave. `parts` are the files beside this one: `words` (Notion's
// text and Markdown), `read`, `write`, `edit` and `database`. Each function is there twice: on the client of a workspace, and on
// `notion` itself, for the workspace that holds the page it names (the first one, for a call that names none).
(parts) => {
  const ORIGINS = ["https://app.notion.com", "https://www.notion.so"];
  const text = parts.words();
  let origin = null;
  // What a record holds. Asked for in a workspace that does not have it, Notion gives a record with the person's role alone ("none"): a
  // page was looked for in the first of two workspaces, and taken for a block there.
  const val = (r) => {
    const held = r && r.value;
    if (held && held.value !== undefined) return held.value;
    return held && Object.keys(held).some((key) => key !== "role") ? held : undefined;
  };
  const dashed = (hex) => hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");
  const newId = () => "xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx".replace(/x/g, () => ((Math.random() * 16) | 0).toString(16));
  // A page's id from an address (its last 32 hex digits before ? and #), from an id with or without dashes, or from what a
  // function gave for a page (`{id}`). A page that is open beside another is the address's `p`.
  const idOf = (given) => {
    const words = String((given && typeof given === "object" ? given.id || given.url : given) || "").trim();
    const beside = words.match(/[?&]p=([0-9a-f]{32})/i);
    const path = beside ? beside[1] : words.includes("/") ? words.split(/[?#]/)[0].split("/").pop() : words;
    const found = path.replace(/-/g, "").match(/([0-9a-f]{32})$/i);
    if (!found) throw new Error(`${JSON.stringify(given)} is not a Notion page's id or address: a page known by its name is found with notion.search`);
    return dashed(found[1].toLowerCase());
  };
  const call = (path, body, user) => {
    const r = notion.__call(origin, path, body || {}, user || "");
    if (r.notSent) throw new Error(r.notSent);
    if (r.status < 200 || r.status >= 300) throw new Error(`${path}: ${r.status} ${String(r.text).slice(0, 300)}`);
    return JSON.parse(r.text);
  };
  // The workspaces of every user signed in, from whichever address holds the login.
  const spaces = () => {
    for (const at of origin ? [origin] : ORIGINS) {
      const r = notion.__call(at, "getSpaces", {}, "");
      if (r.status === 401 || r.status === 403) continue;
      if (r.status < 200 || r.status >= 300) throw new Error(`getSpaces: ${r.status} ${String(r.text).slice(0, 300)}`);
      origin = at;
      return JSON.parse(r.text);
    }
    notion.__signedOut("Notion answered as to no login at app.notion.com and at www.notion.so");
  };

  // Each user signed in, with their workspaces, and what a new page or a time needs of their own: the part of each workspace that
  // lists their private pages, and their time zone.
  const accounts = () => Object.entries(spaces()).map(([userId, data]) => {
    const user = val((data.notion_user || {})[userId]) || {};
    const settings = (val((data.user_settings || {})[userId]) || {}).settings || {};
    const views = Object.entries(data.space_view || {}).map(([id, view]) => ({ id, ...(val(view) || {}) }));
    return {
      userId,
      email: user.email,
      name: user.name,
      timeZone: settings.time_zone,
      spaces: Object.entries(data.space || {}).map(([spaceId, s]) => ({ spaceId, name: (val(s) || {}).name || "", plan: (val(s) || {}).plan_type || (val(s) || {}).subscription_tier, view: (views.find((view) => view.space_id === spaceId) || {}).id })),
    };
  });
  notion.listAccounts = async () => accounts().map(({ userId, email, name, spaces }) => ({ userId, email, name, spaces: spaces.map(({ spaceId, name, plan }) => ({ spaceId, name, plan })) }));

  notion.getClient = async (choice) => {
    const want = typeof choice === "string" ? { workspaceName: choice } : choice || {};
    const known = accounts();
    const lower = (x) => String(x || "").toLowerCase();
    const users = known.filter((a) => !want.email || lower(a.email) === lower(want.email));
    if (!users.length) throw new Error(`No Notion account ${want.email} is signed in; these are: ${known.map((a) => a.email).join(", ")}`);
    for (const a of users) {
      const space = a.spaces.find((x) => (!want.workspaceName || lower(x.name).includes(lower(want.workspaceName))) && (!want.spaceId || x.spaceId === want.spaceId));
      if (space) return client(a, space);
    }
    throw new Error(`No workspace ${want.workspaceName || want.spaceId || ""} for that account; these are: ${users.flatMap((a) => a.spaces.map((s) => s.name)).join(", ")}`);
  };

  const client = (account, space) => {
    const user = account.userId;
    const ask = (path, body) => call(path, body, user);
    // What Notion holds of these ids, by id; one it does not show is left out.
    const records = (table, ids) => {
      const found = {};
      for (let at = 0; at < ids.length; at += 100) {
        const got = ask("syncRecordValues", { requests: ids.slice(at, at + 100).map((id) => ({ pointer: { table, id, spaceId: space.spaceId }, version: -1 })) });
        for (const [id, record] of Object.entries((got.recordMap || {})[table] || {})) if (val(record)) found[id] = val(record);
      }
      return found;
    };
    // One change of Notion's, sent once and then looked at: `look` reads again and says as `wrong` what is not as asked. An
    // answer that never came may still have been a change made.
    const save = (operations, what, look) => {
      let failure = null;
      try {
        const r = notion.__call(origin, "saveTransactions", { requestId: newId(), transactions: [{ id: newId(), spaceId: space.spaceId, operations }] }, user);
        if (r.notSent) failure = { sure: true, words: r.notSent };
        // Notion says what it did not take at the end of a long answer.
        const why = (String(r.text).match(/"debugMessage":"((?:[^"\\]|\\.)*)"/) || [])[1] || String(r.text).slice(0, 300);
        if (!failure && (r.status < 200 || r.status >= 300)) failure = { sure: r.status >= 400 && r.status < 500 && r.status !== 408, words: `saveTransactions: ${r.status} ${why}` };
      } catch (e) { failure = { words: String((e && e.message) || e) }; }
      if (failure && failure.sure) throw new Error(`Nothing was changed: ${failure.words}`);
      const seen = look();
      if (seen.wrong) throw new Error(`It is not sure that ${what} (${failure ? failure.words : seen.wrong}): read the page before you do it again`);
      return seen;
    };
    const view = () => {
      if (!space.view) throw new Error(`Notion names no list of private pages in ${space.name}: give the page a parent`);
      return space.view;
    };
    const kit = { user, space: space.spaceId, spaceName: space.name, timeZone: account.timeZone, origin, val, idOf, newId, ask, records, save, view, pageUrl: (id) => `${origin}/p/${id.replace(/-/g, "")}` };
    const read = parts.read(kit, text), write = parts.write(kit, text, read), edit = parts.edit(kit, text, read, write), database = parts.database(kit, text, read, write);
    kit.addRow = database.addRow;
    return {
      find: read.find,
      currentUser: { id: user, email: account.email, name: account.name },
      currentSpace: { id: space.spaceId, name: space.name, plan: space.plan },
      search: read.search,
      getPage: read.getPage,
      queryDatabase: read.queryDatabase,
      appendMarkdown: write.appendMarkdown,
      createPage: write.createPage,
      setTitle: write.setTitle,
      ...edit,
      ...database,
    };
  };

  // The client of the workspace that holds the page a call names, looked for only when there are several.
  const holding = async (given) => {
    const all = accounts().flatMap((account) => account.spaces.map((space) => [account, space]));
    let id = null;
    try { id = idOf(Array.isArray(given) ? given[0] : given); } catch (e) { /* a call that names no page */ }
    if (id && all.length > 1) {
      for (const [account, space] of all) {
        const r = notion.__call(origin, "syncRecordValues", { requests: [{ pointer: { table: "block", id, spaceId: space.spaceId }, version: -1 }] }, account.userId);
        if (r.status === 200 && val((JSON.parse(r.text).recordMap.block || {})[id])) return client(account, space);
      }
    }
    if (!all.length) throw new Error("The person's Notion login has no workspace");
    return client(...all[0]);
  };
  // In every workspace, each page with the name of its own when there are several.
  notion.search = async (query, options) => {
    const all = accounts().flatMap((account) => account.spaces.map((space) => [account, space]));
    const found = all.flatMap(([account, space]) => client(account, space).find(query, options).map((page) => ({ ...page, ...(all.length > 1 ? { workspace: space.name } : {}) })));
    const limit = (typeof options === "number" ? options : (options || {}).limit) || 10;
    return found.sort((a, b) => b.hits - a.hits).slice(0, limit).map(({ hits, score, ...page }) => page);
  };
  for (const name of ["getPage", "queryDatabase", "appendMarkdown", "createPage", "setTitle", "edit", "trash", "restore", "comment", "createDatabase", "addRow", "setRow"]) {
    notion[name] = async (...given) => (await holding(given[0] && given[0].parent ? given[0].parent : given[0]))[name](...given);
  }
}
