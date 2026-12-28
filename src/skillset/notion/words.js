// Notion's text and Markdown (`client.js`). Notion keeps a text as pieces, each its words and the marks they carry:
// `[["Words with "], ["bold", [["b"]]]]`. A date, a person or a page in a text is one piece of its own, `‣`, with what it
// stands for as its mark.
() => {
  const SIGNS = [["c", "`"], ["i", "*"], ["b", "**"], ["s", "~~"]];
  const INLINE = /\*\*\*(.+?)\*\*\*|\*\*(.+?)\*\*|~~(.+?)~~|`([^`]+)`|\[([^\]]+)\]\(([a-z]+:[^\s)]+|\/[^\s)]*)\)|(https?:\/\/[^\s<>()[\]]*[^\s<>()[\].,;:!?'"*`])|\*([^*\s](?:[^*]*[^*\s])?)\*|(?<!\w)_([^_\s](?:[^_]*[^_\s])?)_(?!\w)/g;
  // The sign of a list, a heading or a to-do, which is no word of the block that has it.
  const LEAD = /^\s*(?:#{1,6} |(?:[-*+•] )?\[[ xX]\] |[-*+•] |\d+[.)] |> ?)/;

  const day = (d) => {
    const at = (date, time) => (time ? `${date} ${time}` : date);
    return d.end_date ? `${at(d.start_date, d.start_time)} → ${at(d.end_date, d.end_time)}` : at(d.start_date, d.start_time);
  };

  // What a piece says: its words, or what the one thing it is stands for (`names`: people and pages by their ids).
  const said = ([words, marks], names) => {
    const [kind, what] = (marks || [])[0] || [];
    if (words === "⁍") return String(what);
    if (words !== "‣") return words;
    if (kind === "d") return day(what);
    if (what && typeof what === "object") return what.title || what.href || "";
    return `${kind === "u" ? "@" : ""}${(names || {})[what] || what || ""}`;
  };

  const plain = (rich, names) => (rich || []).map((piece) => said(piece, names)).join("");

  const markdown = (rich, names) => (rich || []).map((piece) => {
    const words = said(piece, names), marks = piece[1] || [];
    const [, before, inner, after] = words.match(/^(\s*)([^]*?)(\s*)$/);
    if (!inner || words !== piece[0]) return words;
    let out = inner;
    for (const [mark, sign] of SIGNS) if (marks.some(([m]) => m === mark)) out = sign + out + sign;
    const link = marks.find(([m]) => m === "a");
    return before + (link && link[1] !== inner ? `[${out}](${link[1]})` : out) + after;
  }).join("");

  const alike = (a, b) => JSON.stringify(a || []) === JSON.stringify(b || []);
  const joined = (rich) => {
    const out = [];
    for (const [words, marks] of rich) {
      const last = out[out.length - 1];
      if (!words) continue;
      if (last && words !== "‣" && last[0] !== "‣" && words !== "⁍" && last[0] !== "⁍" && alike(last[1], marks)) last[0] += words;
      else out.push(marks && marks.length ? [words, marks] : [words]);
    }
    return out;
  };

  // A line's Markdown as Notion's pieces. A sign after a backslash is itself.
  const hidden = (words) => words.replace(/\\([\\`*_~[\]()#|>-])/g, (_, sign) => String.fromCharCode(0xe000 + sign.charCodeAt(0)));
  const shown = (words) => words.replace(/[\ue000-\ue07f]/g, (sign) => String.fromCharCode(sign.charCodeAt(0) - 0xe000));
  const pieces = (words, marks) => {
    const out = [];
    let last = 0;
    for (const m of words.matchAll(INLINE)) {
      out.push([shown(words.slice(last, m.index)), marks]);
      const [whole, both, bold, strike, code, link, href, bare, star, line] = m;
      const within = (inner, ...own) => pieces(inner, [...marks, ...own]);
      if (both) out.push(...within(both, ["b"], ["i"]));
      else if (bold) out.push(...within(bold, ["b"]));
      else if (strike) out.push(...within(strike, ["s"]));
      else if (code) out.push([shown(code), [...marks, ["c"]]]);
      else if (link) out.push(...within(link, ["a", shown(href)]));
      else if (bare) out.push([shown(bare), [...marks, ["a", shown(bare)]]]);
      else out.push(...within(star || line, ["i"]));
      last = m.index + whole.length;
    }
    out.push([shown(words.slice(last)), marks]);
    return out;
  };
  const rich = (words) => {
    const out = joined(pieces(hidden(String(words)), []));
    return out.length ? out : [[""]];
  };

  // The words as they stand in a block, for words a script gives with Markdown's signs.
  const bare = (words) => plain(rich(String(words).replace(LEAD, "")));

  // Where `words` stand in `text`, any space for any other: as they are written, else whatever their case. `fit` says how well:
  // whole words ("one" stands in "gone" too) before parts of them, then those written the same.
  const places = (text, words) => {
    const parts = String(words).trim().split(/\s+/).filter(Boolean).map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    if (!parts.length) return [];
    for (const flags of ["g", "gi"]) {
      const letter = (at) => at >= 0 && at < text.length && /[\p{L}\p{N}]/u.test(text[at]);
      const found = [...text.matchAll(new RegExp(parts.join("\\s+"), flags))].map((m) => {
        const from = m.index, to = from + m[0].length;
        const whole = !(letter(from - 1) && letter(from)) && !(letter(to) && letter(to - 1));
        return { from, to, fit: (whole ? 2 : 0) + (flags === "g" ? 1 : 0) };
      });
      if (found.length) return found;
    }
    return [];
  };

  // The pieces before, within and after the places `from` to `to` of what a text says.
  const cut = (whole, from, to, names) => {
    const before = [], taken = [], after = [];
    let at = 0;
    for (const piece of whole || []) {
      const words = said(piece, names), start = at, end = (at += words.length);
      if (end <= from) before.push(piece);
      else if (start >= to) after.push(piece);
      else if (start >= from && end <= to) taken.push(piece);
      else if (words !== piece[0]) throw new Error(`Nothing was changed: ${JSON.stringify(words)} is one thing in Notion (a date, a person, a page), no words: give all of it`);
      else {
        const part = (a, b) => (a < b ? [[words.slice(a, b), piece[1]]] : []);
        before.push(...part(0, from - start));
        taken.push(...part(Math.max(0, from - start), Math.min(words.length, to - start)));
        after.push(...part(to - start, words.length));
      }
    }
    return { before, taken, after };
  };

  // New words in the looks of those they replace, unless they bring looks of their own.
  const replaced = (whole, [from, to], words, names) => {
    const { before, taken, after } = cut(whole, from, to, names);
    const old = taken.length && said(taken[0]) === taken[0][0] ? taken[0][1] || [] : [];
    return joined([...before, ...rich(words).map(([one, marks]) => [one, marks && marks.length ? marks : old]), ...after]);
  };
  const marked = (whole, [from, to], mark, names) => {
    const { before, taken, after } = cut(whole, from, to, names);
    return joined([...before, ...taken.map(([one, marks]) => [one, mark ? [...(marks || []).filter(([m]) => m !== mark), [mark]] : (marks || []).filter(([m]) => !"bisc".includes(m))]), ...after]);
  };

  return { plain, markdown, rich, bare, places, replaced, marked };
}
