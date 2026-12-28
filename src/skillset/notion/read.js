// Finding and reading in Notion (`client.js`): a page as Markdown, with its tables and the rows of its databases, and a
// database's rows by the names of its columns.
(kit, text) => {
  const { records, ask, idOf, pageUrl, val, space } = kit;
  const MARKS = { header: "# ", sub_header: "## ", sub_sub_header: "### ", bulleted_list: "- ", numbered_list: "1. ", quote: "> " };
  const LINKED = { image: "Picture", bookmark: "Bookmark", embed: "Embed", video: "Video", file: "File", pdf: "PDF", audio: "Audio" };
  const isDatabase = (b) => /^collection_view/.test((b && b.type) || "");
  const collectionOf = (b) => (b && (b.collection_id || ((b.format || {}).collection_pointer || {}).id)) || null;
  const words = (b, names) => text.plain(((b && b.properties) || {}).title, names);
  // The name of a page, or of a database, which its collection keeps.
  const titleOf = (b) => (isDatabase(b) ? text.plain((records("collection", [collectionOf(b)])[collectionOf(b)] || {}).name) : words(b));
  const ticked = (rich) => /^yes$/i.test(text.plain(rich));

  // What Notion sent with an answer: the blocks, the people's and pages' names, the collections of databases, what was said of them.
  const keeper = () => {
    const held = { blocks: {}, names: {}, collections: {}, talks: [], comments: {} };
    held.keep = (map) => {
      const each = (table, take) => Object.entries((map && map[table]) || {}).forEach(([id, record]) => { const value = val(record); if (value) take(id, value); });
      each("block", (id, b) => { held.blocks[id] = b; if (b.type === "page") held.names[id] = words(b); });
      each("notion_user", (id, user) => { held.names[id] = user.name || user.email; });
      each("collection", (id, c) => { held.collections[id] = c; });
      each("discussion", (id, talk) => { if (!talk.resolved) held.talks.push(talk); });
      each("comment", (id, c) => { if (c.alive !== false) held.comments[id] = c; });
    };
    return held;
  };

  // The pages a search finds, those with more of its words in their title first.
  const find = (query, options) => {
    const o = typeof options === "number" ? { limit: options } : options || {};
    const res = ask("search", { type: "BlocksInSpace", query: String(query || ""), spaceId: space, limit: o.limit || 10, sort: { field: o.sort || "relevance" }, source: "quick_find_input_change", filters: { isDeletedOnly: !!o.trash, excludeTemplates: !!o.excludeTemplates, isNavigableOnly: o.pagesOnly !== false, requireEditPermissions: false, includePublicPagesWithoutExplicitAccess: true, ancestors: [], createdBy: [], editedBy: [], lastEditedTime: {}, createdTime: {} } });
    const held = keeper();
    held.keep(res.recordMap);
    const low = String(query || "").toLowerCase().split(/\s+/).filter(Boolean);
    const found = (res.results || []).map((r) => {
      const block = held.blocks[r.id] || {};
      const title = isDatabase(block) ? text.plain((held.collections[collectionOf(block)] || {}).name) : words(block, held.names);
      return { id: r.id, title, type: isDatabase(block) ? "database" : block.type, url: pageUrl(r.id), score: r.score || 0, hits: low.filter((w) => title.toLowerCase().includes(w)).length };
    });
    return found.sort((a, b) => b.hits - a.hits || b.score - a.score);
  };
  const search = async (query, options) => find(query, options).map(({ id, title, type, url }) => ({ id, title, type, url }));

  // A database's columns, the title first: Notion gives them in no order of theirs.
  const columns = (schema) => Object.entries(schema).sort(([, a], [, b]) => (b.type === "title") - (a.type === "title"));
  // A row's values by the names of its columns; what Notion works out by itself (a formula, a rollup) it does not send.
  const values = (row, schema, names) => {
    const out = {}, properties = row.properties || {};
    for (const [id, column] of columns(schema)) {
      if (id in properties) out[column.name] = column.type === "checkbox" ? (ticked(properties[id]) ? "Yes" : "No") : text.plain(properties[id], names);
    }
    return out;
  };
  const kinds = (schema) => Object.fromEntries(columns(schema).map(([, c]) => c).map((c) => [c.name, c.options ? `${c.type}: ${c.options.map((o) => o.value).join(", ")}` : c.type]));

  const rows = (collectionId, viewId, options) => {
    const o = options || {}, limit = o.limit || 50;
    const q = ask("queryCollection", { collection: { id: collectionId, spaceId: space }, collectionView: { id: viewId, spaceId: space }, loader: { type: "reducer", reducers: { collection_group_results: { type: "results", limit } }, searchQuery: String(o.query || ""), userTimeZone: "UTC" } });
    const held = keeper();
    held.keep(q.recordMap);
    const collection = held.collections[collectionId] || {}, schema = collection.schema || {};
    const results = ((q.result || {}).reducerResults || {}).collection_group_results || {};
    const list = (results.blockIds || []).map((id) => ({ id, ...values(held.blocks[id] || {}, schema, held.names) }));
    return { name: text.plain(collection.name), columns: columns(schema).map(([, c]) => c.name), types: kinds(schema), rows: list, ...(results.hasMore ? { hasMore: true } : {}) };
  };

  // A page's blocks with all that is inside them, but not what its sub-pages and databases hold.
  const load = (id) => {
    const held = keeper(), { blocks } = held;
    let cursor = { stack: [] }, n = 0;
    do {
      const r = ask("loadPageChunk", { pageId: id, limit: 100, cursor, chunkNumber: n++, verticalColumns: false });
      held.keep(r.recordMap);
      cursor = r.cursor || {};
    } while (cursor.stack && cursor.stack.length && n < 20);
    const inside = (k) => (!blocks[k] || (k !== id && blocks[k].type === "page") ? [] : blocks[k].content || []);
    for (let level = 0; level < 12; level++) {
      const need = [], see = [id];
      while (see.length) for (const child of inside(see.pop())) (child in blocks ? see : need).push(child);
      if (!need.length) break;
      const got = records("block", need);
      for (const child of need) blocks[child] = got[child] || null;
    }
    held.inside = inside;
    return held;
  };

  // Blocks as lines of Markdown, a level of indent for what is inside another.
  const lines = (held, ids, depth) => ids.flatMap((id) => {
    const b = held.blocks[id], pad = "  ".repeat(depth);
    if (!b || b.alive === false) return [];
    const { names } = held, p = b.properties || {}, title = text.markdown(p.title, names), within = (more) => lines(held, b.content || [], depth + more);
    if (b.type === "page") return [`${pad}Sub-page: ${words(b, names)} (${id})`];
    if (isDatabase(b)) {
      const out = [], name = (found) => `${pad}Database: ${found.name || "Untitled"} (${id})`;
      try {
        const found = rows(collectionOf(b), (b.view_ids || [])[0]);
        out.push(name(found));
        for (const row of found.rows) out.push(`${pad}  Row ${row.id}: ${Object.entries(row).filter(([name]) => name !== "id").map(([name, x]) => `${name}: ${x}`).join(" | ")}`);
      } catch (e) { out.push(name({}), `${pad}  ${e.message}`); }
      return out;
    }
    if (b.type === "divider") return [`${pad}---`];
    if (b.type === "column_list" || b.type === "column") return within(0);
    if (b.type === "code") return [`${pad}\`\`\`${text.plain(p.language)}`, ...text.plain(p.title).split("\n").map((line) => pad + line), `${pad}\`\`\``];
    if (b.type === "table") {
      const order = (b.format || {}).table_block_column_order || [];
      const cells = (b.content || []).map((row) => held.blocks[row]).filter((row) => row && row.alive !== false).map((row) => `${pad}| ${order.map((c) => text.markdown((row.properties || {})[c], names).replace(/\|/g, "\\|")).join(" | ")} |`);
      if (cells.length && (b.format || {}).table_block_column_header) cells.splice(1, 0, `${pad}|${order.map(() => " --- |").join("")}`);
      return cells;
    }
    if (LINKED[b.type]) return [`${pad}${LINKED[b.type]}: ${[title || text.plain(p.caption, names), text.plain(p.link || p.source)].filter(Boolean).join(" ")}`, ...within(1)];
    const box = b.type === "to_do" ? (ticked(p.checked) ? "- [x] " : "- [ ] ") : "";
    return [`${pad}${MARKS[b.type] || ""}${box}${title}`, ...within(1)];
  });

  const getPage = async (idOrUrl) => {
    const id = idOf(idOrUrl), held = load(id), page = held.blocks[id];
    if (!page) throw new Error(`Notion shows no page ${id} in ${kit.spaceName}: it may be in another workspace (notion.listAccounts), in the trash, or not shared with the person`);
    const out = { id, title: words(page, held.names), url: pageUrl(id) };
    if (page.parent_table === "collection") {
      const collection = held.collections[page.parent_id] || records("collection", [page.parent_id])[page.parent_id];
      if (collection) out.properties = values(page, collection.schema || {}, held.names);
    }
    if (isDatabase(page)) out.title = text.plain((held.collections[collectionOf(page)] || {}).name);
    if (page.alive === false) out.inTrash = true;
    const comments = held.talks.flatMap((talk) => (talk.comments || []).map((one) => held.comments[one]).filter(Boolean).map((one) => ({ by: held.names[one.created_by_id], words: text.markdown(one.text, held.names), ...(talk.parent_id === id ? {} : { on: words(held.blocks[talk.parent_id], held.names) }) })));
    if (comments.length) out.comments = comments;
    return { ...out, markdown: lines(held, isDatabase(page) ? [id] : held.inside(id), 0).filter((line) => line.trim()).join("\n") };
  };

  // The database an id or an address names: a database itself, or a page that holds one.
  const databaseOf = (given) => {
    const id = idOf(given);
    let b = records("block", [id])[id];
    if (b && !isDatabase(b)) {
      const inside = Object.entries(records("block", b.content || [])).filter(([, one]) => isDatabase(one) && one.alive !== false);
      if (inside.length > 1) throw new Error(`${id} is a page with ${inside.length} databases (${inside.map(([one]) => one).join(", ")}): name one of them`);
      b = inside.length ? { id: inside[0][0], ...inside[0][1] } : null;
    }
    const view = ((b && b.view_ids) || [])[0];
    const collection = collectionOf(b) || (view && collectionOf(records("collection_view", [view])[view]));
    if (!collection) throw new Error(`${id} is not a database: read it with getPage`);
    return { id: b.id || id, collection, view };
  };

  const queryDatabase = async (idOrUrl, options) => {
    const { id, collection, view } = databaseOf(idOrUrl);
    const o = typeof options === "number" ? { limit: options } : options;
    return { id, url: pageUrl(id), ...rows(collection, view, o) };
  };

  return { find, search, getPage, queryDatabase, databaseOf, isDatabase, load, lines, words, titleOf, values };
}
