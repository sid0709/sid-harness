// A Notion database made, and its rows added and changed by the names of its columns (`client.js`). A value is written as the
// column keeps it: a tick, a number, one of its options, a day.
(kit, text, read, write) => {
  const { records, save, idOf, newId, pageUrl, user, space } = kit;
  const { pointer, holding } = write;
  const COLORS = ["blue", "green", "orange", "purple", "pink", "yellow", "red", "brown", "gray"];
  const TYPES = { title: "title", text: "text", words: "text", number: "number", select: "select", tags: "multi_select", multi_select: "multi_select", date: "date", day: "date", checkbox: "checkbox", tick: "checkbox", url: "url", link: "url", email: "email", phone: "phone_number", phone_number: "phone_number" };
  const lower = (words) => String(words).trim().toLowerCase();
  // A column's key begins with a letter: keys of digits alone come first in an object, whatever order they were put in.
  const short = () => "abcdefghijklmnopqrstuvwxyz"[Math.floor(Math.random() * 26)] + Math.random().toString(36).slice(2, 5).padEnd(3, "x");
  const option = (value, n) => ({ id: newId(), value: String(value).trim(), color: COLORS[n % COLORS.length] });

  const moment = (words, what) => {
    const m = String(words).trim().match(/^(\d{4}-\d{2}-\d{2})(?:[T ](\d{2}:\d{2})(?::\d{2}(?:\.\d+)?)?)?$/);
    if (!m) throw new Error(`Nothing was changed: ${what} is a day, "2027-01-15", or a day and a time, "2027-01-15 14:00", not ${JSON.stringify(words)}`);
    return { date: m[1], time: m[2] };
  };
  const date = (given, what) => {
    const span = typeof given === "object" ? [given.start || given.date, given.end] : String(given).split(/\s*(?:→|\/|\.\.)\s*/);
    const from = moment(span[0], what), to = span[1] ? moment(span[1], what) : null, timed = !!(from.time || (to && to.time));
    return [["‣", [["d", {
      type: `date${timed ? "time" : ""}${to ? "range" : ""}`,
      start_date: from.date,
      ...(timed ? { start_time: from.time || "00:00", time_zone: (typeof given === "object" && given.timeZone) || kit.timeZone || "UTC" } : {}),
      ...(to ? { end_date: to.date, ...(timed ? { end_time: to.time || "00:00" } : {}) } : {}),
    }]]]];
  };

  // A value as the pieces its column holds; an option the column does not have yet goes to `fresh`, as typing it in Notion makes it.
  const kept = (column, given, fresh) => {
    const what = `${column.name} (${column.type})`;
    if (given === null || given === "" || (Array.isArray(given) && !given.length)) return [];
    const chosen = (one) => {
      const known = [...(column.options || []), ...fresh].find((o) => lower(o.value) === lower(one));
      if (known) return known.value;
      if (column.type === "status") throw new Error(`Nothing was changed: ${what} takes one of ${(column.options || []).map((o) => o.value).join(", ")}, not ${JSON.stringify(one)}`);
      fresh.push(option(one, (column.options || []).length + fresh.length));
      return fresh[fresh.length - 1].value;
    };
    switch (column.type) {
      case "title": case "text": return text.rich(given);
      case "number": {
        const number = typeof given === "number" ? given : Number(String(given).replace(/[\s,$€£₩%]/g, ""));
        if (!Number.isFinite(number)) throw new Error(`Nothing was changed: ${what} takes a number, not ${JSON.stringify(given)}`);
        return [[String(number)]];
      }
      case "checkbox": return [[given === true || /^(yes|true|x|done|on|1)$/i.test(String(given).trim()) ? "Yes" : "No"]];
      case "select": case "status": return [[chosen(given)]];
      case "multi_select": return [[(Array.isArray(given) ? given : String(given).split(",")).map((one) => chosen(String(one).trim())).join(",")]];
      case "date": return date(given, what);
      case "url": return [[String(given), [["a", String(given)]]]];
      case "email": case "phone_number": return [[String(given)]];
      case "person": {
        if (/^(me|i)$/i.test(String(given).trim())) return [["‣", [["u", user]]]];
        return [["‣", [["u", idOf(given)]]]];
      }
      case "relation": return (Array.isArray(given) ? given : [given]).flatMap((one, n) => [...(n ? [[","]] : []), ["‣", [["p", idOf(one), space]]]]);
      default: throw new Error(`Nothing was changed: ${what} is not set here: Notion works it out, or it is set in Notion's own page`);
    }
  };

  // Values by the names of columns, as the columns' own ids and pieces; and what the columns' lists of options gain by them.
  const filled = (schema, values, options) => {
    if (!values || typeof values !== "object" || Array.isArray(values)) throw new Error('A row is {column: value}, like {Name: "Write the guide", Status: "Done"}');
    const named = Object.entries(schema), out = {};
    for (const [name, given] of Object.entries(values)) {
      if (given === undefined) continue;
      const column = named.find(([, c]) => lower(c.name) === lower(name)) || (/^(title|name)$/i.test(name) ? named.find(([, c]) => c.type === "title") : null);
      if (!column) throw new Error(`Nothing was changed: the database has no column ${JSON.stringify(name)}; its columns are ${named.map(([, c]) => `${c.name} (${c.type})`).join(", ")}`);
      const fresh = options[column[0]] = options[column[0]] || [];
      out[column[0]] = kept(column[1], given, fresh);
    }
    return out;
  };
  const gained = (collection, schema, options) => Object.entries(options).filter(([, fresh]) => fresh.length).map(([id, fresh]) => ({ pointer: pointer("collection", collection), path: ["schema", id], command: "updateCollectionPropertySchema", args: { primitiveOp: { command: "set", args: { ...schema[id], options: [...(schema[id].options || []), ...fresh] } } } }));
  const schemaOf = (collection) => {
    const held = records("collection", [collection])[collection];
    if (!held || !held.schema) throw new Error("Notion shows no columns of that database");
    return held.schema;
  };

  // Rows as blocks to be, and what must stand in them afterwards.
  const added = (collection, properties, markdowns) => {
    const operations = [], made = [];
    properties.forEach((props, n) => {
      const adds = write.adding([{ type: "page", properties: props, inside: write.parse(markdowns[n]), own: { parent_table: "collection" } }], collection, null);
      operations.push(...adds.operations);
      made.push(...adds.made.map((m) => (m.parent === collection ? { ...m, parent: m.id } : m)));
    });
    return { operations, made, rows: made.filter((m) => m.parent === m.id).map((m) => m.id) };
  };
  const standing = (made) => {
    const held = records("block", made.map((m) => m.id));
    const wrong = made.filter((m) => { const b = held[m.id]; return !b || b.alive === false || Object.entries(m.properties || {}).some(([id, rich]) => text.markdown(rich) !== text.markdown((b.properties || {})[id])); });
    return { held, wrong: wrong.length ? `${wrong.length} of ${made.length} do not show` : "" };
  };

  // `addRow(database, {column: value}, markdown)`: a row, or several from a list; the Markdown is the row's own page.
  const addRow = async (database, values, markdown) => {
    const { id, collection } = read.databaseOf(database), schema = schemaOf(collection), options = {};
    const all = Array.isArray(values) ? values : [values];
    if (!all.length) throw new Error("addRow needs a row, {column: value}, or a list of them");
    const properties = all.map((one) => filled(schema, one, options));
    const adds = added(collection, properties, all.map(() => markdown));
    const { held } = save([...gained(collection, schema, options), ...adds.operations], "the rows were added", () => standing(adds.made));
    const now = options && Object.values(options).some((fresh) => fresh.length) ? schemaOf(collection) : schema;
    return { verified: true, database: id, url: pageUrl(id), rows: adds.rows.map((row) => ({ id: row, url: pageUrl(row), ...read.values(held[row], now, {}) })) };
  };

  // `setRow(row, {column: value})`: the values named, the others as they were; null empties one.
  const setRow = async (row, values) => {
    const id = idOf(row), b = records("block", [id])[id];
    if (!b || b.alive === false) throw new Error(`Notion shows no row ${id} in ${kit.spaceName}`);
    if (b.parent_table !== "collection") throw new Error(`${id} is no row of a database: a page's words are changed with edit(page, changes), its title with setTitle`);
    const collection = b.parent_id, schema = schemaOf(collection), options = {}, properties = filled(schema, values, options);
    if (!Object.keys(properties).length) throw new Error("setRow needs what to set, {column: value}");
    const { held } = save([...gained(collection, schema, options), holding(id, properties)], "the row was changed", () => standing([{ id, properties }]));
    return { verified: true, id, url: pageUrl(id), ...read.values(held[id], schemaOf(collection), {}) };
  };

  // A new database in a page (or, with no parent, a private one of its own): `columns` by name, each a kind or a list of options.
  const createDatabase = async (...given) => {
    const o = given.length === 1 && given[0] && given[0].columns ? given[0] : { parent: given[0], title: given[1], columns: given[2], rows: given[3] };
    const title = String(o.title || "").trim();
    if (!title || !o.columns || typeof o.columns !== "object") throw new Error('createDatabase needs a title and its columns: createDatabase(parentIdOrAddress, "Tasks", {Name: "title", Status: ["To do", "Done"], Due: "date", Price: "number", Done: "checkbox"}, rows)');
    const schema = {}, wanted = Object.entries(Array.isArray(o.columns) ? Object.fromEntries(o.columns.map((c) => (typeof c === "string" ? [c, "text"] : [c.name, c.options || c.type]))) : o.columns);
    const titled = wanted.find(([, kind]) => kind === "title") || wanted.find(([, kind]) => kind === "text" || kind === "") || ["Name", "title"];
    if (!wanted.includes(titled)) wanted.unshift(titled);
    for (const column of wanted) {
      const [name, kind] = column;
      if (column === titled) schema.title = { name, type: "title" };
      else if (Array.isArray(kind)) schema[short()] = { name, type: "select", options: kind.map(option) };
      else if (TYPES[lower(kind)]) schema[short()] = { name, type: TYPES[lower(kind)], ...(/select/.test(TYPES[lower(kind)]) ? { options: [] } : {}) };
      else throw new Error(`Nothing was made: ${JSON.stringify(kind)} is no kind of column: ${Object.keys(TYPES).join(", ")}, or a list of options`);
    }
    const options = {}, rows = (o.rows || []).map((row) => filled(schema, row, options));
    for (const [id, fresh] of Object.entries(options)) if (fresh.length) schema[id].options = [...(schema[id].options || []), ...fresh];
    const parent = o.parent ? idOf(o.parent) : null, id = newId(), collection = newId(), view = newId(), now = Date.now();
    const by = { created_time: now, last_edited_time: now, created_by_table: "notion_user", created_by_id: user, last_edited_by_table: "notion_user", last_edited_by_id: user };
    const order = [titled[0], ...wanted.map(([name]) => name).filter((name) => name !== titled[0])].map((name) => Object.keys(schema).find((key) => schema[key].name === name));
    const adds = added(collection, rows, rows.map(() => ""));
    const block = { id, type: parent ? "collection_view" : "collection_view_page", collection_id: collection, view_ids: [view], alive: true, space_id: space, format: { collection_pointer: pointer("collection", collection) }, ...by, ...(parent ? { parent_id: parent, parent_table: "block" } : { parent_id: space, parent_table: "space", permissions: [{ type: "user_permission", role: "editor", user_id: user }] }) };
    const place = parent ? { pointer: pointer("block", parent), path: ["content"] } : { pointer: pointer("space_view", kit.view()), path: ["private_pages"] };
    save([
      { pointer: pointer("block", id), path: [], command: "set", args: block },
      { pointer: pointer("collection", collection), path: [], command: "set", args: { id: collection, schema, name: [[title]], parent_id: id, parent_table: "block", alive: true, space_id: space, migrated: true } },
      { pointer: pointer("collection_view", view), path: [], command: "set", args: { id: view, type: "table", name: "Table", parent_id: id, parent_table: "block", alive: true, space_id: space, page_sort: adds.rows, format: { collection_pointer: pointer("collection", collection), table_properties: order.map((property) => ({ property, visible: true })) } } },
      { ...place, command: "listAfter", args: { id } },
      ...adds.operations,
    ], "the database was made", () => {
      const seen = adds.made.length ? standing(adds.made) : { wrong: "" }, held = records("collection", [collection])[collection], b = records("block", [id])[id];
      return { wrong: seen.wrong || (b && b.alive !== false && held && Object.keys(schema).every((key) => (held.schema || {})[key]) ? "" : "it does not show") };
    });
    return { verified: true, title, ...(parent ? { page: pageUrl(parent) } : { private: true, workspace: kit.spaceName }), ...(await read.queryDatabase(id, { limit: Math.max(50, rows.length) })) };
  };

  return { addRow, setRow, createDatabase };
}
