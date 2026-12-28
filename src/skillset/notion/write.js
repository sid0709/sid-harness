// Markdown written into Notion as blocks (`client.js`), in one change of the page, and read again before it is said to be there.
(kit, text, read) => {
  const { records, save, idOf, newId, pageUrl, user, space } = kit;
  const HEADINGS = ["header", "sub_header", "sub_sub_header"];
  const LANGUAGES = { js: "JavaScript", javascript: "JavaScript", jsx: "JavaScript", ts: "TypeScript", typescript: "TypeScript", tsx: "TypeScript", py: "Python", python: "Python", sh: "Shell", shell: "Shell", bash: "Bash", zsh: "Shell", json: "JSON", html: "HTML", css: "CSS", rs: "Rust", rust: "Rust", go: "Go", java: "Java", kt: "Kotlin", swift: "Swift", c: "C", cpp: "C++", cs: "C#", rb: "Ruby", php: "PHP", sql: "SQL", yaml: "YAML", yml: "YAML", xml: "XML", md: "Markdown", markdown: "Markdown", diff: "Diff", mermaid: "Mermaid", docker: "Docker", dockerfile: "Docker", graphql: "GraphQL", r: "R" };
  const said = (words) => ({ title: text.rich(words) });

  const cells = (line) => line.trim().replace(/\\\|/g, "\u0000").replace(/^\||\|$/g, "").split("|").map((cell) => cell.trim().replace(/\u0000/g, "|"));

  // The rows of a table's lines, without the line of dashes.
  const table = (lines) => lines.filter((line) => !/^\s*\|?\s*:?-{3,}/.test(line)).map(cells);

  // Markdown as blocks to be: `{type, properties, format, inside}`. An item with more spaces before it is inside the one above.
  const parse = (markdown) => {
    const top = [], open = [], lines = String(markdown || "").replace(/\r/g, "").split("\n");
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i], words = line.trim(), indent = line.replace(/\t/g, "  ").length - line.replace(/\t/g, "  ").trimStart().length;
      if (!words) continue;
      let node, m;
      if ((m = words.match(/^(`{3,}|~{3,})\s*([\w+#-]*)/))) {
        const code = [];
        for (i++; i < lines.length && !lines[i].trim().startsWith(m[1]); i++) code.push(lines[i].slice(Math.min(indent, lines[i].length - lines[i].trimStart().length)));
        node = { type: "code", properties: { title: [[code.join("\n")]], language: [[LANGUAGES[m[2].toLowerCase()] || "Plain Text"]] } };
      } else if (words.startsWith("|")) {
        const from = i;
        while (i + 1 < lines.length && lines[i + 1].trim().startsWith("|")) i++;
        const all = lines.slice(from, i + 1), rows = table(all), order = rows[0].map((_, n) => `c${n}`);
        const row = (one) => ({ type: "table_row", properties: Object.fromEntries(order.map((c, n) => [c, text.rich(one[n] || "")])) });
        node = { type: "table", format: { table_block_column_order: order, table_block_column_header: rows.length < all.length }, inside: rows.map(row) };
      } else if ((m = words.match(/^(#{1,6}) (.*)/))) node = { type: HEADINGS[Math.min(m[1].length, 3) - 1], properties: said(m[2]) };
      else if ((m = words.match(/^(?:[-*+] )?\[([ xX])\] (.*)/))) node = { type: "to_do", properties: { ...said(m[2]), checked: [[m[1] === " " ? "No" : "Yes"]] }, list: true };
      else if (/^(-{3,}|\*{3,}|_{3,})$/.test(words)) node = { type: "divider" };
      else if ((m = words.match(/^[-*+•] (.*)/))) node = { type: "bulleted_list", properties: said(m[1]), list: true };
      else if ((m = words.match(/^\d+[.)] (.*)/))) node = { type: "numbered_list", properties: said(m[1]), list: true };
      else if ((m = words.match(/^> ?(.*)/))) node = { type: "quote", properties: said(m[1]) };
      else if ((m = words.match(/^!\[([^\]]*)\]\((https?:\/\/[^\s)]+)\)$/))) node = { type: "image", properties: { source: [[m[2]]], ...(m[1] ? { caption: text.rich(m[1]) } : {}) }, format: { display_source: m[2] } };
      else node = { type: "text", properties: said(words) };
      while (open.length && open[open.length - 1].indent >= indent) open.pop();
      const above = open.length ? open[open.length - 1].node : null;
      if (above) (above.inside = above.inside || []).push(node);
      else top.push(node);
      if (node.list) open.push({ indent, node });
      else if (!above) open.length = 0;
    }
    return top;
  };

  const pointer = (table, id) => ({ table, id, spaceId: space });
  // What a block holds set anew: Notion takes the words, the tick and the cells of a block that is there by this operation alone.
  const holding = (id, properties) => ({ pointer: pointer("block", id), path: ["properties"], command: "updateBlockPropertyValue", args: { primitiveOp: { command: "update", args: properties } } });
  const inserted = (parent, id, place) => ({ pointer: pointer("block", parent), path: ["content"], command: place && place.before ? "listBefore" : "listAfter", args: { id, ...(place && typeof place.before === "string" ? { before: place.before } : {}), ...(place && place.after ? { after: place.after } : {}) } });

  // What makes the blocks inside `parent`: at its end, or at `place` (`{after: id}`, `{before: id}`, `{before: true}` for the
  // top). `made` is what must stand there afterwards.
  const adding = (nodes, parent, place) => {
    const operations = [], made = [], now = Date.now();
    const add = (node, within, at) => {
      const id = newId();
      const args = { id, type: node.type, parent_id: within, parent_table: "block", alive: true, space_id: space, created_time: now, last_edited_time: now, created_by_table: "notion_user", created_by_id: user, last_edited_by_table: "notion_user", last_edited_by_id: user, ...(node.own || {}) };
      if (node.properties) args.properties = node.properties;
      if (node.format) args.format = node.format;
      operations.push({ pointer: pointer("block", id), path: [], command: "set", args });
      if (args.parent_table === "block") operations.push(inserted(within, id, at));
      made.push({ id, type: node.type, properties: node.properties, parent: within });
      let last = null;
      for (const child of node.inside || []) last = add(child, id, last ? { after: last } : null);
      return id;
    };
    const top = [];
    let last = null;
    for (const node of nodes) top.push((last = add(node, parent, last ? { after: last } : place)));
    return { operations, made, top };
  };

  // Which of the blocks do not stand as they were made: by what Notion holds of them, and of the lists they are in.
  const missing = (made) => {
    const held = records("block", [...new Set(made.flatMap((m) => [m.id, m.parent]))]);
    const same = (m, b) => b && b.alive !== false && b.type === m.type && Object.entries(m.properties || {}).every(([name, rich]) => text.markdown(rich) === text.markdown((b.properties || {})[name]));
    const listed = (m) => { const parent = held[m.parent]; return !parent || !parent.content || parent.content.includes(m.id); };
    return { held, gone: made.filter((m) => !same(m, held[m.id]) || !listed(m)) };
  };

  const placed = (at) => (at === "top" ? { before: true } : at && at !== "end" ? { after: idOf(at) } : null);

  const write = (nodes, parent, at, what) => {
    const { operations, made, top } = adding(nodes, parent, placed(at));
    const { held, gone } = save(operations, what, () => { const seen = missing(made); return { ...seen, wrong: seen.gone.length ? `${seen.gone.length} of ${made.length} blocks do not show` : "" }; });
    return { held, made, top, gone };
  };
  // Blocks as Markdown again, from what Notion holds of them.
  const again = (held, ids) => read.lines({ blocks: held, names: {} }, ids, 0).join("\n");

  const appendMarkdown = async (page, markdown, options) => {
    const id = idOf(page), nodes = parse(markdown);
    if (!nodes.length) throw new Error("appendMarkdown needs the text to write, as Markdown");
    const { held, made, top } = write(nodes, id, (options || {}).at, "the text was written");
    return { verified: true, id, url: pageUrl(id), wrote: `${made.length} of ${made.length} blocks`, saved: again(held, top) };
  };

  // A new page: under another, as a row of a database, or with no parent among the person's private pages.
  const createPage = async (...given) => {
    const o = given.length === 1 && given[0] && typeof given[0] === "object" ? given[0] : { ...(given[3] || {}), parent: given[0], title: given[1], markdown: given[2] };
    const title = String(o.title || "").trim();
    if (!title) throw new Error('createPage needs a title: createPage(parentIdOrAddress, "Title", markdown), with null for the parent for a private page of its own');
    const node = { type: "page", properties: { title: [[title]] }, inside: parse(o.markdown), ...(o.icon ? { format: { page_icon: String(o.icon) } } : {}) };
    const parent = o.parent ? idOf(o.parent) : null;
    // A page of a database is a row of it.
    if (parent && read.isDatabase(records("block", [parent])[parent])) return kit.addRow(parent, { title }, o.markdown);
    let made;
    if (parent) made = write([node], parent, o.at, "the page was made");
    else {
      const view = kit.view();
      node.own = { parent_table: "space", permissions: [{ type: "user_permission", role: "editor", user_id: user }] };
      const adds = adding([node], space, null);
      adds.operations.push({ pointer: pointer("space_view", view), path: ["private_pages"], command: "listAfter", args: { id: adds.top[0] } });
      const seen = save(adds.operations, "the page was made", () => {
        const got = missing(adds.made), listed = (records("space_view", [view])[view] || {}).private_pages || [];
        return { ...got, wrong: got.gone.length || !listed.includes(adds.top[0]) ? "it does not show among the private pages" : "" };
      });
      made = { ...adds, held: seen.held };
    }
    const id = made.top[0], inside = (made.held[id] || {}).content || [];
    return { verified: true, id, title, url: pageUrl(id), ...(parent ? {} : { private: true, workspace: kit.spaceName }), wrote: `${made.made.length} of ${made.made.length} blocks`, saved: again(made.held, inside) };
  };

  const setTitle = async (page, title) => {
    const id = idOf(page), wanted = String(title || "").trim();
    if (!wanted) throw new Error("setTitle needs the new title");
    const b = records("block", [id])[id];
    if (!b) throw new Error(`Notion shows no page ${id} in ${kit.spaceName}`);
    const collection = read.isDatabase(b) ? read.databaseOf(id).collection : null;
    const operation = collection ? { pointer: pointer("collection", collection), path: ["name"], command: "set", args: [[wanted]] } : holding(id, { title: [[wanted]] });
    const now = () => (collection ? text.plain((records("collection", [collection])[collection] || {}).name) : read.words(records("block", [id])[id]));
    save([operation], "the title was set", () => ({ wrong: now() === wanted ? "" : "the old title still shows" }));
    return { verified: true, id, url: pageUrl(id), title: wanted };
  };

  return { appendMarkdown, createPage, setTitle, parse, table, adding, pointer, holding };
}
