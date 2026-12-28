// What Slides hands out when slides are copied: its own record of them, as the commands that would make the same slides elsewhere.
// This reads them (`google_slides/editor.js` works by it). 12 begins a slide and names its layout; 3 makes a box, 22 a table; 15 gives
// words; 41 makes a list (one whose mark holds a % counts); and 17 gives words their looks: bold (0), italic (1), a link (8), and at the
// end of a paragraph whether it is an item of a list (27) and how deep it stands (18).
() => {
  // The places a box may have in a layout, as Slides numbers them (54): for text, for a title in the middle, a subtitle, a title.
  const PLACE = { BODY: 1, MIDDLE: 4, SUBTITLE: 13, TITLE: 15 };
  // A thing's looks come as a list of names and values in turn.
  const look = (list, name) => {
    for (let at = 0; at < (list || []).length; at += 2) if (list[at] === name) return list[at + 1];
    return undefined;
  };
  const alike = (one, other) => JSON.stringify(one) === JSON.stringify(other);

  // The slides of `commands`: each with its layout, its boxes in their order, and the box of its notes. A box has a text, or one for
  // each cell of a table: its words, the mark and the level of each paragraph, and where its words are bold, italic or a link.
  const read = (commands) => {
    const slides = [];
    const counting = new Set();
    let boxes = new Map();
    const textOf = (id, cell) => {
      const { texts } = boxes.get(id);
      if (!texts.some((text) => alike(text.cell, cell))) texts.push({ cell, words: '', marks: [['', 0]], looks: [] });
      return texts.find((text) => alike(text.cell, cell));
    };
    for (const [op, id, ...rest] of commands) {
      const slide = slides[slides.length - 1];
      if (op === 12) {
        slides.push({ id, layout: look(rest[2], 2), boxes: [], notes: null });
        boxes = new Map();
      } else if (slide && (op === 3 || op === 22)) {
        const box = { id, place: op === 3 ? look(rest[2], 54) || 0 : 0, columns: op === 22 ? rest[1].length : 0, texts: [] };
        boxes.set(id, box);
        if (!String(rest[rest.length - 1]).endsWith(':notes')) slide.boxes.push(box);
        else if (box.place === PLACE.BODY) slide.notes = box;
      } else if (op === 15 && boxes.has(id)) {
        const text = textOf(id, rest[0]);
        text.words = text.words.slice(0, rest[1]) + rest[2] + text.words.slice(rest[1]);
        text.marks = text.words.split('\n').map(() => ['', 0]);
      } else if (op === 41 && /%\d/.test(JSON.stringify(rest[2]))) {
        counting.add(`${id} ${rest[1]}`);
      } else if (op === 17 && boxes.has(id)) {
        const [cell, from, to, , looks] = rest;
        const text = textOf(id, cell);
        if (look(looks, 0) === 1) text.looks.push([from, to, 'bold']);
        if (look(looks, 1) === 1) text.looks.push([from, to, 'italic']);
        if (look(looks, 8)) text.looks.push([from, to, 'link', look(looks, 8)]);
        const list = look(looks, 27);
        let end = -1;
        text.words.split('\n').forEach((line, at) => {
          end += line.length + 1;
          if (list && end >= from && end < to) text.marks[at] = [counting.has(`${id} ${list}`) ? 'number' : 'point', look(looks, 18) || 0];
        });
      }
    }
    return slides;
  };

  const EMPTY = { cell: null, words: '', marks: [['', 0]], looks: [] };
  const of = (box, cell = null) => box.texts.find((text) => alike(text.cell, cell)) || EMPTY;
  const boxesOf = (slide) => [...slide.boxes, ...(slide.notes ? [slide.notes] : [])];
  // All that the slides say and how it is ordered, to tell whether they are the same.
  const said = (slides) => JSON.stringify(slides.map((slide) => [slide.id, boxesOf(slide).map((box) => [box.id, box.texts.filter((text) => text.words).map((text) => [text.cell, text.words, text.marks])])]));
  const copyOf = (slides) => JSON.parse(JSON.stringify(slides));
  const inside = (slides, id, box) => boxesOf(slides.find((slide) => slide.id === id)).find((one) => one.id === box.id);
  // The slides with other words in one text.
  const written = (all, id, box, cell, words, marks) => {
    const slides = copyOf(all);
    const own = inside(slides, id, box);
    const place = (text) => text.cell || [0, 0];
    own.texts = [...own.texts.filter((text) => !alike(text.cell, cell)), { cell, words, marks, looks: [] }];
    own.texts.sort((a, b) => place(a)[0] - place(b)[0] || place(a)[1] - place(b)[1]);
    return slides;
  };

  // The slides with `words` in one place, and what is to be selected for it. The words of a paragraph that goes whole take its end with them, so that no empty point is left. Paragraphs that become one keep
  // the mark of the first of them, and new ones take that of the paragraph they come in.
  const changedAt = (all, { id, box, cell, from, to }, words) => {
    const text = of(box, cell);
    const whole = !words && (from === 0 || text.words[from - 1] === '\n') && (to === text.words.length || text.words[to] === '\n');
    const [first, last] = !whole ? [from, to] : to < text.words.length ? [from, to + 1] : [Math.max(0, from - 1), to];
    const ends = (some) => some.split('\n').length - 1;
    const line = ends(text.words.slice(0, first));
    const marks = [...text.marks];
    marks.splice(line + (whole && first === from ? 0 : 1), ends(text.words.slice(first, last)), ...Array(ends(words)).fill(marks[line]));
    return { first, last, should: written(all, id, box, cell, text.words.slice(0, first) + words + text.words.slice(last), marks) };
  };

  const squeeze = (words) => words.replace(/[\s\u200b]+/g, ' ').trim();
  // Where words stand in the slides, however their blanks and quotes are written; the marks of a list are left out when they are not
  // found with them.
  const places = (slides, words) => {
    const word = (one) => one.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/['\u2018\u2019]/g, "['\u2018\u2019]").replace(/["\u201c\u201d]/g, '["\u201c\u201d]');
    for (const given of [words, words.replace(/^[ \t]*(?:[*\u2022\u25cf\u25cb\u25a0-]|\w{1,3}[.)])[ \t]+/gm, '')]) {
      const parts = squeeze(given).split(' ').filter(Boolean).map(word);
      if (!parts.length) continue;
      const within = (text) => [...text.words.matchAll(new RegExp(parts.join('[\\s\u200b]+'), 'g'))];
      const found = slides.flatMap((slide) => boxesOf(slide).flatMap((box) => box.texts.flatMap((text) => within(text).map((one) => ({ id: slide.id, box, cell: text.cell, from: one.index, to: one.index + one[0].length, words: one[0] })))));
      if (found.length) return found;
    }
    return [];
  };

  const titleOf = (slide) => slide.boxes.find((box) => box.place === PLACE.TITLE || box.place === PLACE.MIDDLE);
  const textsOf = (slide) => slide.boxes.filter((box) => box.place === PLACE.BODY || box.place === PLACE.SUBTITLE);
  // Whether a slide has the places that a new one needs: a title with its subtitle, a title with one text, or a title alone.
  const fits = (slide, kind) => {
    const count = (...some) => slide.boxes.filter((box) => some.includes(box.place)).length;
    if (count(PLACE.TITLE, PLACE.MIDDLE) !== 1) return false;
    if (kind === 'opening') return count(PLACE.SUBTITLE) === 1 && !count(PLACE.BODY);
    return kind === 'alone' ? !count(PLACE.BODY, PLACE.SUBTITLE) : count(PLACE.BODY) === 1 && !count(PLACE.SUBTITLE);
  };
  return { read, of, boxesOf, said, copyOf, inside, written, changedAt, squeeze, places, titleOf, textsOf, fits };
}
