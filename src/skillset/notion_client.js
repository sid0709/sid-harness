// The Notion skill's client (`notion.rs`), run once its functions are bound: every call goes through `notion.__call`, which
// sends it with the person's login and holds a write for their leave. Moved from the skill's own scripts (find, read, write),
// which ran as the model's evals until the skill had functions.
(() => {
  const ORIGINS = ["https://app.notion.com", "https://www.notion.so"];
  let origin = null;
  const val = (r) => (r && r.value && r.value.value !== undefined ? r.value.value : r && r.value);
  const words = (b) => ((b && b.properties && b.properties.title) || []).map((t) => t[0]).join("");
  const dashed = (hex) => hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");
  const newId = () => "xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx".replace(/x/g, () => ((Math.random() * 16) | 0).toString(16));
  // A page's id from an address (its last 32 hex digits before ? and #) or from an id with or without dashes.
  const idOf = (given) => {
    const text = String(given || "").trim();
    const path = text.includes("/") ? text.split(/[?#]/)[0].split("/").pop() : text;
    const found = path.replace(/-/g, "").match(/([0-9a-f]{32})$/i);
    if (!found) throw new Error(`${JSON.stringify(given)} is not a Notion page's id or address`);
    return dashed(found[1].toLowerCase());
  };
  const call = (path, body, user) => {
    const r = notion.__call(origin, path, body || {}, user || "");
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
    throw new Error("Notion is not signed in in Sid (no login at app.notion.com or www.notion.so): ask the person to sign in to Notion in Sid.");
  };

  notion.listAccounts = async () => Object.entries(spaces()).map(([userId, data]) => {
    const user = val((data.notion_user || {})[userId]) || {};
    return {
      userId,
      email: user.email,
      name: user.name,
      spaces: Object.entries(data.space || {}).map(([spaceId, s]) => ({ spaceId, name: (val(s) || {}).name || "", plan: (val(s) || {}).plan_type || (val(s) || {}).subscription_tier })),
    };
  });

  notion.getClient = async (choice) => {
    const want = choice || {};
    const accounts = await notion.listAccounts();
    const lower = (x) => String(x || "").toLowerCase();
    const users = accounts.filter((a) => !want.email || lower(a.email) === lower(want.email));
    if (!users.length) throw new Error(`No Notion account ${want.email} is signed in; these are: ${accounts.map((a) => a.email).join(", ")}`);
    let account = users[0], space = null;
    for (const a of users) {
      const s = a.spaces.find((x) => !want.workspaceName || lower(x.name).includes(lower(want.workspaceName)));
      if (s) { account = a; space = s; break; }
    }
    if (!space) throw new Error(`No workspace ${want.workspaceName} for that account; these are: ${users.flatMap((a) => a.spaces.map((s) => s.name)).join(", ")}`);
    return client(account, space);
  };

  const client = (account, space) => {
    const U = account.userId, S = space.spaceId;
    const ask = (path, body) => call(path, body, U);
    const pageUrl = (id) => `${origin}/p/${id.replace(/-/g, "")}`;

    const search = async (query, options) => {
      const o = options || {};
      const res = ask("search", { type: "BlocksInSpace", query: String(query || ""), spaceId: S, limit: o.limit || 10, sort: { field: o.sort || "relevance" }, source: "quick_find_input_change", filters: { isDeletedOnly: false, excludeTemplates: !!o.excludeTemplates, isNavigableOnly: o.pagesOnly !== false, requireEditPermissions: false, includePublicPagesWithoutExplicitAccess: true, ancestors: [], createdBy: [], editedBy: [], lastEditedTime: {}, createdTime: {} } });
      const low = String(query || "").toLowerCase().split(/\s+/).filter(Boolean);
      const found = (res.results || []).map((r) => {
        const block = val((res.recordMap && res.recordMap.block || {})[r.id]) || {};
        const title = words(block);
        return { id: r.id, title, type: block.type, url: pageUrl(r.id), score: r.score || 0, hits: low.filter((w) => title.toLowerCase().includes(w)).length };
      });
      found.sort((a, b) => b.hits - a.hits || b.score - a.score);
      return found.map(({ id, title, type, url }) => ({ id, title, type, url }));
    };

    const rows = (collectionId, viewId, limit) => {
      const q = ask("queryCollection", { collection: { id: collectionId, spaceId: S }, collectionView: { id: viewId, spaceId: S }, loader: { type: "reducer", reducers: { collection_group_results: { type: "results", limit: limit || 50 } }, searchQuery: "", userTimeZone: "UTC" } });
      const collection = val((q.recordMap && q.recordMap.collection || {})[collectionId]) || {};
      const schema = collection.schema || {};
      const ids = (((q.result || {}).reducerResults || {}).collection_group_results || {}).blockIds || [];
      const list = ids.map((id) => {
        const row = { id };
        for (const [p, x] of Object.entries((val((q.recordMap.block || {})[id]) || {}).properties || {})) row[(schema[p] || {}).name || p] = x.map((t) => t[0]).join("");
        return row;
      });
      return { name: (collection.name || []).map((t) => t[0]).join(""), columns: Object.values(schema).map((c) => c.name), rows: list };
    };

    const getPage = async (idOrUrl) => {
      const id = idOf(idOrUrl);
      const blocks = {};
      const keep = (map) => Object.entries(map || {}).forEach(([k, b]) => { blocks[k] = val(b); });
      let cursor = { stack: [] }, n = 0;
      do {
        const r = ask("loadPageChunk", { pageId: id, limit: 100, cursor, chunkNumber: n++, verticalColumns: false });
        keep(r.recordMap && r.recordMap.block);
        cursor = r.cursor || {};
      } while (cursor.stack && cursor.stack.length && n < 20);
      const marks = { header: "# ", sub_header: "## ", sub_sub_header: "### ", bulleted_list: "- ", numbered_list: "1. ", quote: "> " };
      const lines = [];
      const show = (k, depth) => {
        const b = blocks[k], pad = "  ".repeat(depth && depth - 1);
        if (!b || b.alive === false) return;
        if (depth && b.type === "page") return lines.push(`${pad}Sub-page: ${words(b)} (${k})`);
        if (b.type && b.type.startsWith("collection_view")) {
          lines.push(`${pad}Database (collection ${b.collection_id}, view ${(b.view_ids || [])[0]})`);
          try {
            for (const row of rows(b.collection_id, (b.view_ids || [])[0], 50).rows) lines.push(`${pad}  Row ${row.id}: ${Object.entries(row).filter(([name]) => name !== "id").map(([name, x]) => `${name}: ${x}`).join(" | ")}`);
          } catch (e) { lines.push(`${pad}  ${e.message}`); }
          return;
        }
        if (b.type === "divider") { if (depth) lines.push(`${pad}---`); return; }
        const box = b.type === "to_do" ? (b.properties && b.properties.checked && b.properties.checked[0] && b.properties.checked[0][0] === "Yes" ? "[x] " : "[ ] ") : "";
        if (depth) lines.push(pad + (marks[b.type] || "") + box + words(b));
        const kids = depth < 4 ? b.content || [] : [], need = kids.filter((c) => !blocks[c]);
        if (need.length) keep(ask("syncRecordValues", { requests: need.map((c) => ({ pointer: { table: "block", id: c, spaceId: b.space_id || S }, version: -1 })) }).recordMap.block);
        kids.forEach((c) => show(c, depth + 1));
      };
      show(id, 0);
      return { id, title: words(blocks[id]), url: pageUrl(id), markdown: lines.filter((l) => l.trim()).join("\n") };
    };

    const queryDatabase = async (idOrUrl, options) => {
      const id = idOf(idOrUrl);
      const got = ask("syncRecordValues", { requests: [{ pointer: { table: "block", id, spaceId: S }, version: -1 }] });
      const b = val(((got.recordMap || {}).block || {})[id]);
      if (!b || !b.collection_id) throw new Error(`${id} is not a database: read it with getPage`);
      return { id, ...rows(b.collection_id, (b.view_ids || [])[0], (options || {}).limit || 50) };
    };

    // Markdown as Notion's blocks, written in one transaction, then read back as the site holds them.
    const write = (pageId, title, markdown, at) => {
      const page = idOf(pageId), now = Date.now(), ops = [], made = [], open = [];
      const kinds = { "#": "header", "##": "sub_header", "###": "sub_sub_header" };
      let prev = at === "top" ? "top" : at && at !== "end" ? idOf(at) : "";
      const rich = (s) => {
        const out = [], re = /\*\*(.+?)\*\*|\*(.+?)\*|`(.+?)`|\[(.+?)\]\((https?:\/\/[^)\s]+)\)/g;
        let last = 0, m;
        while ((m = re.exec(s))) {
          if (m.index > last) out.push([s.slice(last, m.index)]);
          out.push(m[1] ? [m[1], [["b"]]] : m[2] ? [m[2], [["i"]]] : m[3] ? [m[3], [["c"]]] : [m[4], [["a", m[5]]]]);
          last = re.lastIndex;
        }
        if (last < s.length) out.push([s.slice(last)]);
        return out.length ? out : [[""]];
      };
      const add = (parent, type, properties, format) => {
        const b = newId(), args = { id: b, type, parent_id: parent, parent_table: "block", alive: true, space_id: S, created_time: now, last_edited_time: now, created_by_table: "notion_user", created_by_id: U, last_edited_by_table: "notion_user", last_edited_by_id: U };
        if (properties) args.properties = properties;
        if (format) args.format = format;
        let place = { command: "listAfter", args: { id: b } };
        if (parent === page) {
          if (prev === "top") place = { command: "listBefore", args: { id: b } };
          else if (prev) place.args.after = prev;
          prev = b;
        }
        ops.push({ pointer: { table: "block", id: b, spaceId: S }, path: [], command: "set", args });
        ops.push({ pointer: { table: "block", id: parent, spaceId: S }, path: ["content"], ...place });
        made.push(b);
        return b;
      };
      const root = title ? add(page, "page", { title: [[title]] }) : page, lines = String(markdown || "").split("\n");
      for (let i = 0; i < lines.length; i++) {
        const line = lines[i], text = line.trim(), indent = line.length - line.trimStart().length;
        if (!text) continue;
        if (text.startsWith("|")) {
          const table = [];
          for (; i < lines.length && lines[i].trim().startsWith("|"); i++) {
            const row = lines[i].trim();
            if (!/^\|?\s*:?-{3,}/.test(row)) table.push(row.replace(/^\||\|$/g, "").split("|").map((c) => c.trim()));
          }
          i--;
          const cols = table[0].map((c, n) => "c" + n), t = add(root, "table", null, { table_block_column_order: cols, table_block_column_header: true });
          for (const row of table) {
            const cells = {};
            cols.forEach((c, n) => { cells[c] = rich(row[n] || ""); });
            add(t, "table_row", cells);
          }
          open.length = 0;
          continue;
        }
        let m = text.match(/^(#{1,3}) (.*)/), type = "text", said = text, extra = {};
        if (m) { type = kinds[m[1]]; said = m[2]; }
        else if ((m = text.match(/^[-*] \[([ xX])\] (.*)/))) { type = "to_do"; said = m[2]; extra = { checked: [[m[1] === " " ? "No" : "Yes"]] }; }
        else if ((m = text.match(/^[-*] (.*)/))) { type = "bulleted_list"; said = m[1]; }
        else if ((m = text.match(/^\d+[.)] (.*)/))) { type = "numbered_list"; said = m[1]; }
        else if ((m = text.match(/^> ?(.*)/))) { type = "quote"; said = m[1]; }
        else if (/^(-{3,}|\*{3,})$/.test(text)) type = "divider";
        while (open.length && open[open.length - 1].indent >= indent) open.pop();
        const listed = /list|to_do/.test(type), b = add(listed && open.length ? open[open.length - 1].id : root, type, type === "divider" ? null : { title: rich(said), ...extra });
        if (listed) open.push({ indent, id: b }); else open.length = 0;
      }
      ask("saveTransactions", { requestId: newId(), transactions: [{ id: newId(), spaceId: S, operations: ops }] });
      const got = (ask("syncRecordValues", { requests: made.map((b) => ({ pointer: { table: "block", id: b, spaceId: S }, version: -1 })) }).recordMap || {}).block || {};
      const kept = made.map((b) => val(got[b])).filter((v) => v && v.alive);
      const said = (v) => Object.entries(v.properties || {}).filter(([k]) => k !== "checked").map(([, t]) => t.map((x) => x[0]).join("")).join(" | ");
      return { id: root, url: pageUrl(root), wrote: `${kept.length} of ${made.length} blocks`, blocks: kept.map((v) => (said(v) ? `${v.type}: ${said(v)}` : v.type)) };
    };

    return {
      currentUser: { id: U, email: account.email, name: account.name },
      currentSpace: { id: S, name: space.name, plan: space.plan },
      search,
      getPage,
      queryDatabase,
      appendMarkdown: async (pageIdOrUrl, markdown, options) => write(pageIdOrUrl, "", markdown, (options || {}).at),
      createPage: async (parentIdOrUrl, title, markdown, options) => {
        if (!String(title || "").trim()) throw new Error("createPage needs a title");
        return write(parentIdOrUrl, String(title).trim(), markdown, (options || {}).at);
      },
      setTitle: async (pageIdOrUrl, title) => {
        const id = idOf(pageIdOrUrl);
        ask("saveTransactions", { requestId: newId(), transactions: [{ id: newId(), spaceId: S, operations: [{ pointer: { table: "block", id, spaceId: S }, path: ["properties", "title"], command: "set", args: [[String(title)]] }] }] });
        return { id, url: pageUrl(id), title: String(title) };
      },
    };
  };
})();
