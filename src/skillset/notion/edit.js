// What stands in a Notion page changed where it is (`client.js`): words, ticks, looks and whole blocks, found by what they say;
// a page put in the trash and brought back; a comment. All the changes of a call go out as one, or none does.
(kit, text, read, write) => {
  const { records, save, idOf, newId, pageUrl, user, space } = kit;
  const { pointer, holding } = write;
  const SHAPES = 'Each change is {find: "old words", replace: "new words"}, {after: "words of a block", insert: markdown} or {before: …, insert: …}, {append: markdown}, {check: "words of a to-do"} or {uncheck: …}, {remove: "words of a block"}, or {find: "words", style: "heading 2"}.';
  const BLOCKS = { "heading 1": "header", "heading 2": "sub_header", "heading 3": "sub_sub_header", normal: "text", text: "text", bullets: "bulleted_list", numbers: "numbered_list", "to-do": "to_do", quote: "quote", toggle: "toggle", callout: "callout" };
  const LOOKS = { bold: "b", italic: "i", strike: "s", code: "c", plain: "" };
  const list = (given) => (Array.isArray(given) ? given : [given]);
  const short = (words) => (words.length > 90 ? `${words.slice(0, 90)}…` : words);
  // A change as a script wrote it, as one of few shapes: what is wrong in it is said before anything is asked or sent.
  const asked = (change) => {
    const c = change || {}, is = (key) => c[key] !== undefined && c[key] !== null;
    const words = (key) => { if (typeof c[key] !== "string" || !c[key].trim()) throw new Error(`${key} must hold words. ${SHAPES}`); return c[key]; };
    const blocks = (key) => { const nodes = write.parse(words(key)); if (!nodes.length) throw new Error(`${key} holds nothing to write. ${SHAPES}`); return nodes; };
    if (is("append")) return [{ kind: "insert", nodes: blocks("append") }];
    for (const side of ["after", "before"]) if (is(side)) return [{ kind: "insert", side, words: words(side), nodes: blocks("insert") }];
    for (const [key, on] of [["check", true], ["uncheck", false]]) {
      if (is(key) && typeof c[key] !== "boolean") return list(c[key]).map((one) => ({ kind: "tick", words: String(one), on }));
      if (is(key)) return [{ kind: "tick", words: words("find"), on: c[key] === on }];
    }
    if (is("remove")) return list(c.remove === true ? words("find") : c.remove).map((one) => ({ kind: "remove", words: String(one) }));
    if (is("find") && is("replace")) return [{ kind: "replace", words: words("find"), given: String(c.replace), all: !!c.all }];
    if (is("find") && is("style")) {
      const style = String(c.style).toLowerCase().trim();
      if (!(style in BLOCKS) && !(style in LOOKS)) throw new Error(`${JSON.stringify(c.style)} is no style: ${[...Object.keys(BLOCKS), ...Object.keys(LOOKS)].join(", ")}`);
      return [{ kind: "style", words: words("find"), style, all: !!c.all }];
    }
    throw new Error(`${JSON.stringify(change)} is no change. ${SHAPES}`);
  };

  // `notion.edit(page, changes)`: the changes one after the other on what the page says, then all of them as one change of it.
  const edit = async (page, changes) => {
    const id = idOf(page), wanted = list(changes === undefined ? null : changes).flatMap(asked);
    const held = read.load(id), { blocks, names } = held, operations = [], touched = new Set(), gone = new Set(), made = [];
    if (!blocks[id] || blocks[id].alive === false) throw new Error(`Notion shows no page ${id} in ${kit.spaceName}`);
    if (read.isDatabase(blocks[id])) throw new Error(`${id} is a database: its rows are changed with setRow(row, {column: value})`);
    // The blocks in the order they are read in, as they stand after the changes before.
    const order = () => { const out = []; const walk = (k) => held.inside(k).forEach((c) => { if (blocks[c] && !gone.has(c)) { out.push(c); walk(c); } }); walk(id); return out; };
    const texts = (b) => (b.type === "table_row" ? Object.keys(b.properties || {}) : ["title", "caption"]).filter((name) => (b.properties || {})[name] && b.type !== "page");
    const columns = (row) => ((blocks[blocks[row].parent_id] || {}).format || {}).table_block_column_order || Object.keys(blocks[row].properties || {});
    // A block as the page's Markdown shows it, without what is inside it.
    const shown = (k) => {
      const b = blocks[k];
      if (b.type === "table_row") return `| ${columns(k).map((c) => text.markdown((b.properties || {})[c], names)).join(" | ")} |`;
      return read.lines({ blocks: { [k]: { ...b, content: [] } }, names }, [k], 0).join(" ");
    };
    const put = (block, name, rich) => {
      blocks[block].properties = { ...blocks[block].properties, [name]: rich };
      operations.push(holding(block, { [name]: rich }));
      touched.add(block);
    };

    // Where the words stand: `[block, property, from, to]`, as they are written, or without Markdown's signs. A line of a table
    // is the row whose cells say the same.
    const found = (words, only) => {
      const line = String(words).trim().startsWith("|") ? (write.table([String(words)])[0] || []).map(text.bare) : null;
      if (line) {
        const rows = order().filter((k) => blocks[k].type === "table_row" && columns(k).map((c) => text.plain((blocks[k].properties || {})[c], names).trim()).join("|") === line.map((cell) => cell.trim()).join("|"));
        if (rows.length) return rows.map((k) => [k]);
      }
      for (const given of [String(words).trim(), text.bare(words)]) {
        const out = [];
        for (const k of order()) {
          if (only && blocks[k].type !== only) continue;
          for (const name of texts(blocks[k])) for (const { from, to, fit } of text.places(text.plain(blocks[k].properties[name], names), given)) out.push([k, name, from, to, fit]);
        }
        const best = Math.max(...out.map((one) => one[4]));
        if (out.length) return out.filter((one) => one[4] === best);
      }
      throw new Error(`Nothing was changed: no ${only ? "to-do" : "block"} of the page says ${JSON.stringify(short(String(words)))}. Read it with getPage and give words of one block as they stand there.`);
    };
    const oneBlock = (words, only) => {
      const all = [...new Set(found(words, only).map(([k]) => k))];
      if (all.length === 1) return all[0];
      // The block that says just this, when others say it among more.
      const exact = all.filter((k) => texts(blocks[k]).some((name) => text.plain(blocks[k].properties[name], names).trim() === text.bare(words).trim()));
      if (exact.length === 1) return exact[0];
      throw new Error(`Nothing was changed: ${all.length} blocks say ${JSON.stringify(short(String(words)))}: ${all.slice(0, 5).map((k) => JSON.stringify(short(shown(k)))).join(", ")}. Give more of the words of the one you mean.`);
    };
    const drop = (k) => {
      const parent = blocks[k].parent_id;
      operations.push({ pointer: pointer("block", k), path: [], command: "update", args: { alive: false } });
      operations.push({ pointer: pointer("block", parent), path: ["content"], command: "listRemove", args: { id: k } });
      if (blocks[parent]) blocks[parent].content = (blocks[parent].content || []).filter((c) => c !== k);
      gone.add(k);
    };

    for (const change of wanted) {
      if (change.kind === "insert") {
        const at = change.side ? oneBlock(change.words) : null;
        const parent = at ? blocks[at].parent_id : id;
        let { nodes } = change;
        // Lines of a table beside one of its rows are rows of that table.
        if (at && blocks[at].type === "table_row") {
          if (!nodes.every((node) => node.type === "table")) throw new Error("Nothing was changed: beside a row of a table go rows of it, | like | this |");
          nodes = nodes.flatMap((node) => node.inside).map((row) => ({ type: "table_row", properties: Object.fromEntries(columns(at).map((c, n) => [c, row.properties[`c${n}`] || [[""]]])) }));
        }
        const adds = write.adding(nodes, parent, at ? { [change.side]: at } : null);
        operations.push(...adds.operations);
        made.push(...adds.made);
        for (const m of adds.made) blocks[m.id] = { id: m.id, type: m.type, properties: m.properties, parent_id: m.parent, content: adds.made.filter((one) => one.parent === m.id).map((one) => one.id), format: (adds.operations.find((op) => op.pointer.id === m.id && op.command === "set") || { args: {} }).args.format };
        const content = (blocks[parent] || {}).content || [], where = at ? content.indexOf(at) + (change.side === "after" ? 1 : 0) : content.length;
        if (blocks[parent]) blocks[parent].content = [...content.slice(0, where), ...adds.top, ...content.slice(where)];
      } else if (change.kind === "tick") {
        put(oneBlock(change.words, "to_do"), "checked", [[change.on ? "Yes" : "No"]]);
      } else if (change.kind === "remove") drop(oneBlock(change.words));
      else {
        const all = found(change.words), blocksOf = [...new Set(all.map(([k]) => k))];
        // A line of a table changed into another: each cell gets its own words.
        if (!all[0][1]) {
          const cells = write.table([change.given || ""])[0] || [], row = oneBlock(change.words);
          if (change.kind !== "replace" || cells.length !== columns(row).length) throw new Error("Nothing was changed: a line of a table is changed into another line of as many cells, | like | this |");
          columns(row).forEach((c, n) => put(row, c, text.rich(cells[n])));
          continue;
        }
        if (change.kind === "style" && change.style in BLOCKS) {
          for (const k of change.all ? blocksOf : [oneBlock(change.words)]) {
            blocks[k].type = BLOCKS[change.style];
            operations.push({ pointer: pointer("block", k), path: [], command: "update", args: { type: blocks[k].type } });
            touched.add(k);
          }
          continue;
        }
        if (all.length > 1 && !change.all) throw new Error(`Nothing was changed: the page says ${JSON.stringify(short(change.words))} in ${all.length} places: ${all.slice(0, 5).map(([k]) => JSON.stringify(short(shown(k)))).join(", ")}. Give more of the words around the one you mean, or all: true for every place.`);
        // From the last place to the first, so that the places before keep where they are.
        for (const [k, name, from, to] of all.reverse()) {
          const now = blocks[k].properties[name];
          const next = change.kind === "replace" ? text.replaced(now, [from, to], change.given, names) : text.marked(now, [from, to], LOOKS[change.style], names);
          // A line that lost all its words goes, as it does when a person takes them out.
          if (change.kind === "replace" && !change.given && !text.plain(next, names).trim() && blocks[k].type !== "table_row" && !(blocks[k].content || []).length) drop(k);
          else put(k, name, next);
        }
      }
    }

    const look = () => {
      const ids = [...new Set([...touched, ...gone, ...made.map((m) => m.id)])], now = records("block", ids);
      const same = (k) => { const b = now[k], w = blocks[k]; return b && b.alive !== false && b.type === w.type && [...texts(w), ...(w.type === "to_do" ? ["checked"] : [])].every((name) => text.markdown((b.properties || {})[name], names) === text.markdown((w.properties || {})[name], names)); };
      const wrong = [...ids].filter((k) => (gone.has(k) ? now[k] && now[k].alive !== false : !same(k)));
      return { wrong: wrong.length ? `${wrong.length} of ${ids.length} blocks do not show the change` : "" };
    };
    save(operations, "the page was changed", look);
    const all = read.lines(read.load(id), held.inside(id), 0), changed = [...new Set([...touched, ...made.map((m) => m.id)])].filter((k) => !gone.has(k) && blocks[k].type !== "table").map(shown);
    const whole = all.join("\n");
    return { verified: true, id, url: pageUrl(id), changes: wanted.length, lines: changed.slice(0, 40), ...(whole.length <= 6000 ? { saved: whole } : {}) };
  };

  // Pages, rows and databases put in the trash, where they stay for 30 days, or brought back from it.
  const moved = (given, alive) => {
    const ids = list(given).map(idOf), held = records("block", ids), operations = [], view = {};
    for (const id of ids) {
      const b = held[id];
      if (!b) throw new Error(`Nothing was changed: Notion shows no page ${id} in ${kit.spaceName}`);
      if (b.type !== "page" && !read.isDatabase(b)) throw new Error(`Nothing was changed: ${id} is a block of a page: take it out with edit(page, [{remove: "its words"}])`);
      if ((b.alive !== false) === alive) continue;
      operations.push({ pointer: pointer("block", id), path: [], command: "update", args: alive ? { alive: true } : { alive: false, moved_to_trash_table: "notion_user", moved_to_trash_id: user, moved_to_trash_time: Date.now() } });
      const listOf = b.parent_table === "block" ? [pointer("block", b.parent_id), "content"] : b.parent_table === "space" ? [pointer("space_view", (view.id = view.id || kit.view())), "private_pages"] : null;
      if (listOf) operations.push({ pointer: listOf[0], path: [listOf[1]], command: alive ? "listAfter" : "listRemove", args: { id } });
    }
    const look = () => { const now = records("block", ids); return { wrong: ids.some((id) => !now[id] || (now[id].alive !== false) !== alive) ? `it still shows ${alive ? "in" : "out of"} the trash` : "", now }; };
    const { now } = operations.length ? save(operations, alive ? "it was brought back" : "it was put in the trash", look) : look();
    return { verified: true, inTrash: !alive, pages: ids.map((id) => ({ id, title: read.titleOf(now[id]), url: pageUrl(id) })) };
  };

  const comment = async (page, words, options) => {
    const id = idOf(page), said = String(words || "").trim();
    if (!said) throw new Error("comment needs the words: comment(pageIdOrAddress, \"words\")");
    const discussion = newId(), one = newId(), now = Date.now(), by = { created_by_table: "notion_user", created_by_id: user, created_time: now, last_edited_time: now };
    let on = id;
    if (options && options.on) {
      const held = read.load(id);
      const at = Object.entries(held.blocks).filter(([k, b]) => k !== id && b && b.alive !== false && b.properties && text.places(text.plain(b.properties.title, held.names), text.bare(options.on)).length);
      if (at.length !== 1) throw new Error(`Nothing was written: ${at.length} blocks of the page say ${JSON.stringify(short(String(options.on)))}`);
      on = at[0][0];
    }
    const rich = text.rich(said);
    save([
      { pointer: pointer("discussion", discussion), path: [], command: "set", args: { id: discussion, parent_id: on, parent_table: "block", resolved: false, comments: [one], space_id: space } },
      { pointer: pointer("comment", one), path: [], command: "set", args: { id: one, parent_id: discussion, parent_table: "discussion", text: rich, alive: true, space_id: space, ...by } },
      { pointer: pointer("block", on), path: ["discussions"], command: "listAfter", args: { id: discussion } },
    ], "the comment was written", () => { const got = records("comment", [one])[one]; return { wrong: got && text.markdown(got.text) === text.markdown(rich) ? "" : "it does not show" }; });
    return { verified: true, id, url: pageUrl(id), comment: said };
  };

  return { edit, trash: async (...pages) => moved(pages.flat(), false), restore: async (...pages) => moved(pages.flat(), true), comment };
}
