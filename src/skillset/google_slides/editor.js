// Google Slides' own editor, on a page out of sight (`google_slides/write.rs`). A presentation is changed as a person at the keys
// changes it: a slide is gone to, a box is opened, its words are pasted over, and Slides itself makes the change and keeps it. Things
// are found by Slides' own record of its slides (`record.js`), and read again from it: when the slides are not afterwards what they
// should be, everything is undone, so that a call makes all the changes it was asked for, or none. What went wrong comes back as
// `{failed}`. Slides sends a change to its server by itself; that the server took it (`kept`) is the proof that it is saved.
async (argument, slides) => {
  const { read, of, boxesOf, said, copyOf, inside, squeeze, titleOf, textsOf, fits } = slides;
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (test, ms, step) => {
    const end = performance.now() + ms;
    for (;;) {
      const got = await test();
      if (got) return got;
      if (performance.now() > end) return null;
      await sleep(step);
    }
  };
  if (location.hostname === 'accounts.google.com') return { signedOut: 'Google Slides asks for a sign-in' };
  const not = 'Nothing was changed';
  if (location.hostname !== 'docs.google.com') return { failed: `${not}: Google Slides sent its page to ${location.hostname}.` };

  // A page is asked for one thing at a time; and what takes longer than it is waited for is undone while there is time to.
  if (window.sidEditing && performance.now() - window.sidEditing < 60000) return { failed: `${not}: an earlier change of this presentation is still being made. Wait some seconds, read it, and then go on.` };
  window.sidEditing = performance.now();
  const late = () => performance.now() - window.sidEditing > 24000;

  // The keys, as Slides names them on a Mac and on every other computer.
  const mac = /^mac/i.test(navigator.platform);
  const main = mac ? 'Meta' : 'Control';
  const keys = {
    all: `${main}+a`,
    undo: `${main}+z`,
    slides: `${main}+Alt+Shift+f`,
    boxes: `${main}+Alt+Shift+c`,
    notes: `${main}+Alt+Shift+s`,
    fresh: 'Control+m',
    before: `${main}+ArrowUp`,
    behind: `${main}+ArrowDown`,
    exchange: mac ? 'Meta+Shift+h' : 'Control+h',
    point: `${main}+Shift+8`,
    number: `${main}+Shift+7`,
    bold: `${main}+b`,
    italic: `${main}+i`,
    link: `${main}+k`,
  };
  const codes = { Backspace: 8, Tab: 9, Enter: 13, Escape: 27, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 };
  const frame = () => document.querySelector('iframe.docs-texteventtarget-iframe');
  const editor = () => frame() && frame().contentDocument && frame().contentDocument.querySelector('[contenteditable="true"]');
  const press = (combo, times = 1, node = editor()) => {
    const held = combo.split('+');
    const key = held.pop();
    const keyCode = codes[key] || key.toUpperCase().charCodeAt(0);
    const code = codes[key] ? key : `${/\d/.test(key) ? 'Digit' : 'Key'}${key.toUpperCase()}`;
    const event = { key, code, keyCode, which: keyCode, bubbles: true, cancelable: true, composed: true, metaKey: held.includes('Meta'), ctrlKey: held.includes('Control'), altKey: held.includes('Alt'), shiftKey: held.includes('Shift') };
    for (let n = 0; n < times; n += 1) for (const type of ['keydown', 'keyup']) node.dispatchEvent(new KeyboardEvent(type, event));
  };

  const point = (node, ...types) => {
    const box = node.getBoundingClientRect();
    for (const type of types) node.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, composed: true, view: window, clientX: box.left + 5, clientY: box.top + 5, button: 0 }));
  };
  // How many slides there are: Slides draws only those that are in sight, and says for those who hear it how many there are.
  const film = () => document.querySelectorAll('.punch-filmstrip-thumbnail');
  const count = () => Number(((document.querySelector('#punch-total-slide-count') || {}).textContent || '').replace(/\D/g, '')) || film().length;
  // Goes to the list of the slides. A notice of Slides' own may have taken the keys away: a slide that is pressed gives them back.
  const list = () => {
    if (document.activeElement !== frame()) point(film()[0], 'mousedown', 'mouseup', 'click');
    press(keys.slides);
    press('Home');
  };

  // What is selected, as Slides hands it out: its words, and the commands that would make the same slides, or the same box, elsewhere.
  const copy = () => {
    const data = new DataTransfer();
    editor().dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true, composed: true }));
    return data;
  };
  const copied = () => copy().getData('text/plain').replace(/\n$/, '');
  // Whether a box is selected, and not words in one.
  const holding = () => [...copy().types].some((type) => type.includes('drawings'));
  const record = (of) => {
    try {
      const held = JSON.parse(JSON.parse(copy().getData(`application/x-vnd.google-docs-${of}+wrapped`)).data);
      return held.unresolvedCommands || held.unresolved || [];
    } catch (error) {
      return [];
    }
  };
  // All the slides as they stand. One of them is selected again in the same breath, so that nothing can fall on all of them.
  const lookAll = () => {
    list();
    press(keys.all);
    const all = read(record('drawings-page'));
    press('Home');
    return all;
  };
  const deck = async () => {
    const all = await until(() => {
      const got = lookAll();
      return got.length === count() && got;
    }, 3000, 40);
    if (!all) throw new Error("Slides' editor did not show its slides");
    return all;
  };

  // The presentation is there when it holds the slides it is known to have; or, when others are at work in it, when it stays as it is.
  let now = [];
  let same = 0;
  const loaded = await until(() => {
    if (!editor() || !film().length || !/\/d\/[\w-]+\/edit/.test(location.pathname)) return false;
    const before = said(now);
    now = lookAll();
    same = now.length && now.length === count() && said(now) === before ? same + 1 : 0;
    return same >= 8 || (same && now.length === argument.slides.length && argument.slides.every((id, at) => now[at].id === id));
  }, 20000, 120);
  if (!loaded) {
    window.sidEditing = 0;
    return { failed: `${not}: Google Slides' editor did not open the presentation in time.` };
  }

  const numberOf = (id) => now.findIndex((slide) => slide.id === id) + 1;
  const go = async (id) => {
    const at = numberOf(id) - 1;
    const there = await until(() => {
      list();
      press('ArrowDown', at);
      const got = read(record('drawings-page'));
      return got.length === 1 && got[0].id === id && got[0];
    }, 2000, 40);
    if (!there) throw new Error(`slide ${at + 1} could not be reached in Slides' editor`);
    return there;
  };
  // Opens a box of a slide with all its words selected; an arrow then goes to their start or their end. (The keys that do so with
  // the main one held send the box behind the others, or before them, in words too.) Tab goes from box to box, and within a table
  // from cell to cell.
  const open = async (id, box, cell = null) => {
    const slide = await go(id);
    if (slide.notes && slide.notes.id === box.id) press(keys.notes);
    else {
      press(keys.boxes);
      let found = false;
      for (let step = 0; step < 90 && !found; step += 1) {
        press('Tab');
        found = (record('drawings-object')[0] || [])[1] === box.id;
        if (!found && step % 30 === 29) await sleep(60);
      }
      if (!found) throw new Error(`a box of slide ${numberOf(id)} could not be reached in Slides' editor (it may stand in a group)`);
      press('Enter');
      await until(() => !holding(), 600, 10);
      if (cell && !holding()) press('Tab', cell[0] * box.columns + cell[1]);
    }
    const words = of(box, cell).words;
    const there = await until(() => {
      if (holding()) return false;
      press(keys.all);
      return copied() === words && !holding();
    }, 1000, 25);
    if (!there) throw new Error(`the words of a box of slide ${numberOf(id)} could not be selected in Slides' editor`);
  };

  // Puts words in the place of what is selected. Slides takes a paste a moment after it was given, out of the box that copying writes
  // to as well: so that box is let come to rest first, and nothing is copied until the slide shows the words.
  let changed = 0;
  const changes = () => {
    changed = performance.now();
  };
  const paste = async (box, words) => {
    const shown = () => [...document.querySelectorAll(`[id*=${JSON.stringify(`-${box.id}-paragraph-`)}]`)].filter((node) => !node.id.startsWith('filmstrip')).map((node) => node.textContent.replace(/\s/g, '')).join('\n');
    const data = new DataTransfer();
    data.setData('text/plain', words);
    await until(() => !squeeze(editor().textContent), 400, 5);
    const before = shown();
    editor().focus({ preventScroll: true });
    editor().dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true, composed: true }));
    const lines = words.split('\n').map((line) => line.replace(/\s/g, '')).filter(Boolean);
    await until(() => shown() !== before && lines.every((line) => shown().includes(line)), 1200, 10);
    changes();
    await sleep(30);
  };

  // The slides as they are now, when they are what they should be.
  const settled = async (should) => {
    const want = said(should);
    const got = await until(async () => {
      const all = await deck();
      return said(all) === want && all;
    }, 1800, 60);
    if (got) now = got;
    else throw new Error(said(await deck()) === said(now) ? 'this account may only read the presentation, or Slides did not take the change' : 'Slides did not make it as it was asked for');
  };
  const written = (id, box, cell, words, marks) => slides.written(now, id, box, cell, words, marks);
  const brief = (words) => `"${squeeze(words).slice(0, 80)}"`;

  // From the end of some paragraphs to their start, selecting them or not. A Mac has a key for it; the one of other computers may move
  // the box, so there the caret goes by the letters a reader sees.
  const letters = (words) => [...new Intl.Segmenter().segment(words)].length;
  const back = (lines, held = '') => (mac ? press(`${held}Alt+ArrowUp`, lines.length) : press(`${held}ArrowLeft`, letters(lines.join('\n'))));
  // Gives the paragraphs of a box their marks and levels, from the last to the first, for what is pasted takes those of the paragraph
  // it was pasted in. Paragraphs that stand together with one mark are marked together, or each would begin a list of its own; and
  // they leave the list they are in first, for a list has one kind of mark in all its paragraphs.
  const mark = async (id, box, marks) => {
    let { marks: has, words } = of(inside([await go(id)], id, box));
    const lines = words.split('\n');
    const right = () => has.length === marks.length && JSON.stringify(has) === JSON.stringify(marks);
    if (right()) return;
    await open(id, inside([await go(id)], id, box));
    press('ArrowRight');
    for (let last = marks.length - 1, first; last >= 0; last = first - 1) {
      const [kind] = marks[last];
      for (first = last; first > 0 && marks[first - 1][0] === kind; first -= 1);
      const some = has.slice(first, last + 1).map(([own]) => own);
      if (some.every((own) => own === kind)) back(lines.slice(first, last + 1));
      else {
        back(lines.slice(first, last + 1), 'Shift+');
        const own = some.every((one) => one === 'number') ? 'number' : 'point';
        const steps = some.every((one) => !one) ? [] : some.every((one) => one === own) ? [own] : [own, own];
        for (const step of [...steps, kind].filter(Boolean)) {
          await sleep(20);
          press(keys[step]);
        }
        await sleep(40);
        press('ArrowLeft');
      }
      if (first > 0) press('ArrowLeft');
    }
    changes();
    has = of(inside([await go(id)], id, box)).marks;
    if (right()) return;
    await open(id, inside([await go(id)], id, box));
    press('ArrowRight');
    for (let at = marks.length - 1; at >= 0; at -= 1) {
      back([lines[at]]);
      const more = marks[at][1] - (has[at] || ['', 0])[1];
      if (marks[at][0] && more) press(more > 0 ? 'Tab' : 'Shift+Tab', Math.abs(more));
      if (at) press('ArrowLeft');
    }
    changes();
    await sleep(40);
  };
  // Selects some of the words of a box, and lets what is copied say whether they are the right ones.
  const select = async (id, box, cell, from, to) => {
    const { words } = of(box, cell);
    await open(id, box, cell);
    press('ArrowLeft');
    press('ArrowRight', letters(words.slice(0, from)));
    press('Shift+ArrowRight', letters(words.slice(from, to)));
    if (!(await until(() => copied() === words.slice(from, to).replace(/\n$/, ''), 300, 20))) throw new Error(`the place of ${brief(words.slice(from, to))} could not be reached in Slides' editor`);
  };
  // A field of a dialog of Slides' own that the keys go to, and words put in one.
  const field = () => (document.activeElement && document.activeElement.tagName === 'INPUT' ? document.activeElement : null);
  const fill = (box, words) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(box, words);
    box.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: words }));
  };
  // Makes words from `start` on bold or italic where they should be, and no others: what is pasted may have taken its looks from the
  // words before it. Then the links, through the dialog for them.
  const dress = async (id, box, looks, start) => {
    for (const style of ['bold', 'italic']) {
      const text = of(inside(now, id, box));
      const is = (some, at) => some.some(([from, to, one]) => one === style && at >= from && at < to);
      const wrong = [...Array(text.words.length).keys()].filter((at) => at >= start && text.words[at] !== '\n' && is(text.looks, at) !== is(looks, at));
      for (let from = 0, to; from < wrong.length; from = to) {
        for (to = from + 1; wrong[to] === wrong[to - 1] + 1; to += 1);
        await select(id, inside(now, id, box), null, wrong[from], wrong[to - 1] + 1);
        press(keys[style]);
        changes();
        await sleep(30);
      }
    }
    for (const [from, to, , address] of looks.filter((one) => one[2] === 'link')) {
      await select(id, inside(now, id, box), null, from, to);
      press(keys.link);
      if (!(await until(field, 3000, 20))) throw new Error('the dialog for a link did not open');
      fill(field(), address);
      await sleep(200);
      press('Enter', 1, field());
      await until(() => !field(), 1500, 20);
      changes();
    }
    if (looks.length) now = await deck();
    const has = of(inside(now, id, box)).looks;
    if (!looks.every(([from, to, ...style]) => has.some(([start, end, ...one]) => start <= from && end >= to && one.join() === style.join()))) throw new Error('Slides did not give the words their looks');
  };

  // Writes lines in a box: in place of all that stands there, or under it.
  const write = async (id, box, { words, marks, looks }, more) => {
    const own = inside(now, id, box);
    const old = of(own);
    const under = more && old.words;
    await open(id, own);
    if (under) {
      press('ArrowRight');
      press('Enter');
    } else if (old.words) press('Backspace');
    if (words) await paste(box, words);
    changes();
    // Lines that name no mark of their own go on as the last one there is.
    const all = [...(under ? old.marks : []), ...marks.map(([kind, level]) => (kind === 'same' ? [under ? old.marks[old.marks.length - 1][0] : '', 0] : [kind, level]))];
    if (words) await mark(id, box, all);
    await settled(written(id, box, null, under ? `${old.words}\n${words}` : words, all));
    const from = under ? old.words.length + 1 : 0;
    if (looks) await dress(id, box, looks.map(([start, end, ...style]) => [start + from, end + from, ...style]), from);
  };
  const touched = new Set();
  const slideOf = (id) => {
    const slide = now.find((one) => one.id === id);
    if (!slide) throw new Error('a slide that was named is not there any more: read the presentation again');
    return slide;
  };
  const change = async (edit) => {
    const { id } = slideOf(edit.slide);
    if (edit.title) {
      const box = titleOf(slideOf(id));
      if (!box) throw new Error(`slide ${numberOf(id)} has no title in its layout: change its words with find and replace`);
      await write(id, box, edit.title);
    }
    if (edit.text) {
      const boxes = textsOf(slideOf(id));
      if (boxes.length !== 1) throw new Error(`slide ${numberOf(id)} has ${boxes.length || 'no'} box${boxes.length > 1 ? 'es' : ''} for text in its layout: change its words with find and replace`);
      await write(id, boxes[0], edit.text, edit.more);
    }
    if (edit.notes) {
      if (!slideOf(id).notes) throw new Error(`slide ${numberOf(id)} has no notes`);
      await write(id, slideOf(id).notes, edit.notes);
    }
    touched.add(id);
    return 1;
  };

  // Every place at once, through Slides' own dialog for it, which reaches into groups too. Its fields and buttons are known by their
  // order: whether capitals count, whether the words are a pattern, whether accents are passed over.
  const exchange = async (found, words) => {
    const should = copyOf(now);
    for (const { id, box, cell } of found) {
      const text = of(inside(should, id, box), cell);
      text.words = of(box, cell).words.split(found[0].words).join(words);
    }
    await go(found[0].id);
    press(keys.exchange);
    const dialog = () => field() && field().closest('[role="dialog"]');
    const boxes = () => (dialog() ? [...dialog().querySelectorAll('input:not([type="checkbox"])')] : []);
    if (!(await until(() => boxes().length === 2, 4000, 20))) return false;
    const [asked, first] = [dialog(), field()];
    [...asked.querySelectorAll('input[type="checkbox"]')].forEach((box, at) => box.checked !== (at === 0) && box.click());
    for (const [at, given] of [found[0].words, words].entries()) fill(boxes()[at], given);
    const button = () => [...asked.querySelectorAll('button:not([aria-label])')][1];
    await sleep(150);
    const ready = button() && (await until(() => !button().disabled, 1500, 20));
    if (ready) button().click();
    changes();
    await sleep(120);
    press('Escape', 1, first);
    await sleep(40);
    if (!ready) return false;
    await settled(should);
    return true;
  };
  const replace = async (edit) => {
    const found = slides.places(edit.slide ? now.filter((slide) => slide.id === edit.slide) : now, edit.find);
    const where = edit.slide ? `slide ${numberOf(edit.slide)}` : 'the presentation';
    if (!found.length) throw new Error(`${brief(edit.find)} does not stand in ${where}: read it again and give its words as they are`);
    if (found.length > 1 && !edit.all) throw new Error(`${brief(edit.find)} stands in ${where} ${found.length} times (slide ${[...new Set(found.map(({ id }) => numberOf(id)))].join(', ')}): give more of the words around the one you mean, name its slide, or pass all: true`);
    for (const { id } of found) touched.add(id);
    const alike = found.every((one) => one.words === found[0].words) && !/\n/.test(found[0].words + edit.words);
    const every = alike && now.flatMap((slide) => boxesOf(slide).flatMap((box) => box.texts)).reduce((sum, text) => sum + text.words.split(found[0].words).length - 1, 0) === found.length;
    if (every && edit.words && (await exchange(found, edit.words))) return found.length;
    // From the last to the first: the places before stay where they are.
    for (const one of found.reverse()) {
      if (late()) throw new Error('it takes too long: give fewer changes in one call');
      const own = { ...one, box: inside(now, one.id, one.box) };
      const { first, last, should } = slides.changedAt(now, own, edit.words);
      await select(own.id, own.box, own.cell, first, last);
      if (edit.words) await paste(own.box, edit.words);
      else press('Backspace');
      changes();
      await settled(should);
    }
    return found.length;
  };

  const remove = async (edit) => {
    const { id } = slideOf(edit.slide);
    await go(id);
    press('Backspace');
    changes();
    await settled(copyOf(now).filter((slide) => slide.id !== id));
    return 1;
  };
  const move = async (id, to) => {
    const from = numberOf(id) - 1;
    const place = Math.max(0, Math.min(now.length - 1, to));
    if (from === place) return 0;
    await go(id);
    press(place < from ? keys.before : keys.behind, Math.abs(place - from));
    changes();
    const should = copyOf(now);
    should.splice(place, 0, ...should.splice(from, 1));
    await settled(should);
    touched.add(id);
    return 1;
  };

  // The menu of the layouts: the one submenu of the menu for slides that shows pictures.
  const visible = (what) => [...document.querySelectorAll(what)].filter((node) => node.getBoundingClientRect().width > 0);
  const layouts = async () => {
    point(document.querySelector('#punch-slide-menu'), 'mouseover', 'mousedown', 'mouseup');
    await until(() => visible('.goog-submenu').length, 1500, 20);
    for (const item of visible('.goog-submenu')) {
      point(item, 'mouseover', 'mousemove', 'mousedown', 'mouseup');
      if (await until(() => visible('.goog-palette-cell').length, 500, 20)) return visible('.goog-palette-cell');
    }
    return [];
  };
  // A new slide of the kind. It takes the layout of the one it is made behind: so it is made behind one that has the places, the
  // nearest of them first; and when no slide has them, the layouts of the presentation are tried in turn.
  const fresh = async (kind, at) => {
    const made = async (base) => {
      const before = now;
      await go(base.id);
      press(keys.fresh);
      changes();
      const grown = await until(() => count() === before.length + 1, 2000, 20);
      now = await deck();
      const slide = now.find((one) => !before.some((old) => old.id === one.id));
      if (!grown || !slide) throw new Error('this account may only read the presentation, or Slides did not make a slide');
      return slide;
    };
    const near = now.map((slide, place) => [Math.abs(place + 1 - at), slide]).filter(([, slide]) => fits(slide, kind)).sort((a, b) => a[0] - b[0]);
    const slide = await made(near.length ? near[0][1] : now[Math.max(0, at - 1)]);
    if (fits(slide, kind)) return slide.id;
    for (let cell = 0; cell < 40; cell += 1) {
      await go(slide.id);
      const cells = await layouts();
      if (!cells[cell]) break;
      point(cells[cell], 'mouseover', 'mousemove', 'mousedown', 'mouseup', 'click');
      changes();
      await sleep(150);
      if (fits(await go(slide.id), kind)) {
        now = await deck();
        return slide.id;
      }
    }
    press('Escape');
    if (kind === 'alone') return slide.id;
    throw new Error(`no layout of the presentation has the places for it (a title and ${kind === 'opening' ? 'a subtitle' : 'one text'})`);
  };
  const add = async (edit) => {
    let at = edit.after ? numberOf(slideOf(edit.after).id) : edit.after === '' ? 0 : now.length;
    for (const one of edit.slides) {
      if (late()) throw new Error('it takes too long: add fewer slides in one call');
      const id = await fresh(one.kind, at);
      await move(id, at);
      await change({ slide: id, title: one.title.words && one.title, text: one.text.words && one.text, notes: one.notes.words && one.notes });
      at += 1;
    }
    return edit.slides.length;
  };

  // The answers of Slides' server to what its editor sent it.
  const answers = [];
  const heard = new PerformanceObserver((list) => answers.push(...list.getEntries().filter((one) => /\/save$/.test(new URL(one.name).pathname))));
  heard.observe({ type: 'resource' });
  const undone = async (then) => {
    for (let step = 0; step < 150; step += 1) {
      if (said((now = await deck())) === said(then)) return true;
      press(keys.undo);
      await sleep(40);
    }
    return false;
  };

  const found = now;
  let made = 0;
  let kept = false;
  try {
    for (const [at, edit] of argument.edits.entries()) {
      try {
        if (late()) throw new Error('it takes too long: give fewer changes in one call');
        made += await { change, replace, remove, add, move: ({ slide, to }) => move(slideOf(slide).id, to - 1) }[edit.op](edit);
      } catch (error) {
        const why = `${argument.edits.length > 1 ? `change ${at + 1} of ${argument.edits.length}: ` : ''}${error.message}`;
        const back = await undone(found).catch(() => false);
        return { failed: back ? `${not}: ${why}.` : `The presentation may hold part of the changes, which could not be undone: ${why}. Read it before anything else.` };
      }
    }
    kept = !!(await until(() => answers.some((one) => one.startTime >= changed && one.responseStatus === 200), 7000, 50));
  } finally {
    window.sidEditing = 0;
    heard.disconnect();
  }
  const told = (slide) => ({ id: slide.id, texts: boxesOf(slide).flatMap((box) => box.texts.map((text) => text.words)).filter(Boolean) });
  return { changes: made, kept, slides: now.map((slide) => slide.id), touched: now.filter((slide) => touched.has(slide.id)).map(told) };
}
