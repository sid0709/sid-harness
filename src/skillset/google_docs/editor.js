// Google Docs' own editor, on a page out of sight (`google_docs/write.rs`). A document is changed as a person at the keys changes
// it: the caret is moved, words are selected, text is pasted, and Docs itself makes the change and keeps it. Docs draws its page
// on a canvas, so what its editor copies (a `copy` event handed to it) is how the text, and the place of the caret in it, are
// read. Nothing is pasted before the words selected are the ones meant. When the text does not stand there afterwards as it
// should, everything is undone: a call makes all the changes it was asked for, or none. What went wrong comes back as `{failed}`.
// Docs sends a change to its server by itself; that the server took it (`kept`) is the proof that it is saved.
async (argument) => {
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (test, ms, step) => {
    const end = performance.now() + ms;
    for (;;) {
      if (test()) return true;
      if (performance.now() > end) return false;
      await sleep(step);
    }
  };
  if (location.hostname === 'accounts.google.com') return { signedOut: 'Google Docs asks for a sign-in' };
  const not = 'Nothing was changed';
  if (location.hostname !== 'docs.google.com') return { failed: `${not}: Google Docs sent its page to ${location.hostname}.` };

  // A page is asked for one thing at a time; and what takes longer than it is waited for is undone while there is time to.
  if (window.sidEditing && performance.now() - window.sidEditing < 60000) return { failed: `${not}: an earlier change of this document is still being made. Wait some seconds, read the document, and then go on.` };
  window.sidEditing = performance.now();
  const late = () => performance.now() - window.sidEditing > 24000;
  const stopped = (failed) => {
    window.sidEditing = 0;
    return { failed };
  };

  // The keys, as Docs names them on a Mac and on every other computer.
  const mac = /^mac/i.test(navigator.platform);
  const main = mac ? 'Meta' : 'Control';
  const keys = {
    all: `${main}+a`,
    undo: `${main}+z`,
    search: `${main}+f`,
    exchange: mac ? 'Meta+Shift+h' : 'Control+h',
    start: mac ? 'Meta+ArrowUp' : 'Control+Home',
    end: mac ? 'Meta+ArrowDown' : 'Control+End',
    toStart: mac ? 'Shift+Meta+ArrowUp' : 'Control+Shift+Home',
    down: mac ? 'Alt+ArrowDown' : 'Control+ArrowDown',
    editing: `${main}+Alt+Shift+z`,
    suggesting: `${main}+Alt+Shift+x`,
    normal: `${main}+Alt+0`,
    bold: `${main}+b`,
    italic: `${main}+i`,
    underline: `${main}+u`,
    bullets: `${main}+Shift+8`,
    numbers: `${main}+Shift+7`,
  };
  for (let level = 1; level <= 6; level += 1) keys[`heading ${level}`] = `${main}+Alt+${level}`;
  const codes = { Backspace: 8, Enter: 13, Escape: 27, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 };

  const editor = () => {
    const frame = document.querySelector('iframe.docs-texteventtarget-iframe');
    return frame && frame.contentDocument && frame.contentDocument.querySelector('[contenteditable="true"]');
  };
  const press = (combo, times = 1, node = editor()) => {
    const held = combo.split('+');
    const key = held.pop();
    const keyCode = codes[key] || key.toUpperCase().charCodeAt(0);
    const code = codes[key] ? key : `${/\d/.test(key) ? 'Digit' : 'Key'}${key.toUpperCase()}`;
    const event = { key, code, keyCode, which: keyCode, bubbles: true, cancelable: true, composed: true, metaKey: held.includes('Meta'), ctrlKey: held.includes('Control'), altKey: held.includes('Alt'), shiftKey: held.includes('Shift') };
    for (let n = 0; n < times; n += 1) for (const type of ['keydown', 'keyup']) node.dispatchEvent(new KeyboardEvent(type, event));
  };
  const copied = (kind = 'text/plain') => {
    const data = new DataTransfer();
    editor().dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true, composed: true }));
    return data.getData(kind);
  };
  // The whole document: its words, and how they look, suggestions and all, as Docs hands it to another document of its own. The
  // selection is let go in the same breath, so that a paste which is still on its way can never fall on all of it.
  const read = () => {
    press(keys.all);
    const [words, slice] = [copied(), copied('application/x-vnd.google-docs-document-slice-clip+wrapped')];
    press('ArrowLeft');
    let looks = slice;
    try {
      looks = JSON.parse(slice).data;
    } catch (error) {
      looks = words;
    }
    return { words, looks };
  };
  const bare = (words) => words.replace(/\n+$/, '');
  const squeeze = (words) => words.replace(/[\s\u200b]+/g, ' ').trim();
  const brief = (words) => `"${squeeze(words).slice(0, 80)}"`;

  // The document is there when its text is, down to the last words of its export; or, when those are not known or are others (a
  // comment stands there too), when the text stays as it is for a while.
  let now = { words: '', looks: '' };
  const last = squeeze(argument.last || '');
  let same = 0;
  const loaded = await until(() => {
    if (!editor() || !/\/d\/[\w-]+\/edit/.test(location.pathname)) return false;
    const before = now.words;
    now = read();
    same = now.words && now.words === before ? same + 1 : 0;
    const words = squeeze(now.words);
    return (words || !last) && (same >= 5 || (same && last && words.endsWith(last)));
  }, 20000, 200);
  if (!loaded) return stopped(`${not}: Google Docs' editor did not open the document in time.`);

  // Which way of editing is on: Docs names it in the class of its button in every language.
  const way = () => (document.querySelector('#docs-toolbar-mode-switcher') || { className: '' }).className;
  const wanted = argument.suggest ? 'suggest-mode' : 'edit-mode';
  if (way() && !way().includes(wanted)) {
    press(argument.suggest ? keys.suggesting : keys.editing);
    if (!(await until(() => way().includes(wanted), 3000, 50))) return stopped(`${not}: this account may not ${argument.suggest ? 'suggest changes to' : 'edit'} the document${way().includes('suggest-mode') ? ' (it may suggest changes: pass {suggest: true})' : ''}.`);
  }

  // Where words stand in the text, however their blanks and quotes are written. The marks of a list, which the document's export
  // has and its editor does not, are left out when they are not found.
  const places = (words) => {
    const word = (one) => one.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/['\u2018\u2019]/g, "['\u2018\u2019]").replace(/["\u201c\u201d]/g, '["\u201c\u201d]');
    for (const given of [words, words.replace(/^[ \t]*(?:[*\u2022\u25cf\u25cb\u25a0-]|\w{1,3}[.)])[ \t]+/gm, '')]) {
      const parts = squeeze(given).split(' ').filter(Boolean).map(word);
      const found = parts.length ? [...now.words.matchAll(new RegExp(parts.join('[\\s\u200b]+'), 'g'))] : [];
      if (found.length) return found.map((one) => [one.index, one.index + one[0].length]);
    }
    return [];
  };
  const one = (words) => {
    const found = places(words);
    if (found.length === 1) return found[0];
    throw new Error(found.length ? `${brief(words)} stands in the document ${found.length} times: give more of the words around the one you mean` : `${brief(words)} does not stand in the document: read it again and give its words as they are`);
  };

  // Puts the caret where the text before it is as long as the text before `at`. It goes by paragraphs, then by letters, and what
  // is copied up to the caret says how far it came: a table, a picture or an emoji may count otherwise than it is long.
  const place = (at) => {
    const goal = bare(now.words.slice(0, at)).length;
    press(keys.start);
    let here = 0;
    let [near, lost] = [Infinity, 0];
    for (let round = 0; round < 60 && here !== goal && lost < 4; round += 1) {
      if (Math.abs(goal - here) < near) [near, lost] = [Math.abs(goal - here), 0];
      else lost += 1;
      const lines = here < goal ? now.words.slice(here, goal).split('\n').length - 1 : 0;
      if (lines > 1) press(keys.down, lines - 1);
      else press(here < goal ? 'ArrowRight' : 'ArrowLeft', Math.abs(goal - here));
      press(keys.toStart);
      const before = copied();
      if (before) press('ArrowRight');
      here = bare(before).length;
    }
    return here === goal;
  };
  // Selects the text from `from` to `to`, and says whether what is selected is that text. Blank lines before it are stepped over.
  const select = (from, to) => {
    const words = now.words.slice(from, to);
    if (!place(from)) return false;
    const blank = from - bare(now.words.slice(0, from)).length;
    for (let step = 0; step <= blank + 1; step += 1) {
      let grow = words.length;
      for (let round = 0; round < 8 && grow; round += 1) {
        press(grow > 0 ? 'Shift+ArrowRight' : 'Shift+ArrowLeft', Math.abs(grow));
        const got = copied();
        if (bare(got) === words) {
          // The end of a paragraph may have come along unseen: it is let go when the words stand without it.
          if (got !== words) {
            press('Shift+ArrowLeft');
            if (bare(copied()) !== words) press('Shift+ArrowRight');
          }
          return true;
        }
        grow = words.length - got.length;
      }
      press('ArrowLeft');
      press('ArrowRight');
    }
    return false;
  };
  // The field of a dialog of Docs' that the keys go to, and words put in one.
  const field = () => (document.activeElement && document.activeElement.tagName === 'INPUT' ? document.activeElement : null);
  const fill = (box, words) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(box, words);
    box.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: words }));
  };
  // In a table, what is copied up to the caret is whole cells, and says no place: there Docs' own search goes to the words. It
  // takes capitals for small letters, and says by two numbers which one of how many it is at.
  const seek = async (from, to) => {
    const words = now.words.slice(from, to);
    const count = (text) => text.toLowerCase().split(words.toLowerCase()).length - 1;
    const [all, wanted] = [count(now.words), count(now.words.slice(0, from)) + 1];
    if (words.includes('\n')) return false;
    press(keys.start);
    press(keys.search);
    if (!(await until(field, 4000, 20))) return false;
    const box = field();
    const at = () => {
      const said = [...(box.closest('[role="dialog"]') || document).querySelectorAll('span')].map((node) => node.textContent).find((text) => text.length < 24 && /\d\D+\d/.test(text));
      const [first, second] = ((said || '').match(/\d+/g) || [0, 0]).map(Number);
      return first === all ? second : first;
    };
    fill(box, '');
    await until(() => !at(), 300, 15);
    fill(box, words);
    await until(at, 1000, 15);
    for (let step = 0; step < 2 * all && at() !== wanted; step += 1) {
      const was = at();
      press('Enter', 1, box);
      await until(() => at() !== was, 300, 10);
    }
    const there = at() === wanted || (all === 1 && !at());
    press('Escape', 1, box);
    await sleep(20);
    return there && bare(copied()) === words;
  };
  const reach = async (from, to) => {
    if (select(from, to) || (await seek(from, to))) return;
    throw new Error(`the place of ${brief(now.words.slice(from, to))} could not be reached in Docs' editor (words over several cells of a table are changed cell by cell)`);
  };
  const paragraph = (from, to) => {
    const end = now.words.indexOf('\n', to);
    return [now.words.lastIndexOf('\n', from - 1) + 1, end < 0 ? now.words.length : end];
  };

  // Docs takes a paste a moment after it was given, out of the box that copying writes to as well. So the box is let come to
  // rest first (Docs empties it a moment after a copy), and nothing is copied until the paste is in. The caret, which Docs hides
  // while words are selected, says when that is: it shows again, or it has moved.
  let changed = 0;
  const changes = () => {
    changed = performance.now();
  };
  const caret = () => [...document.querySelectorAll('.kix-cursor')].map((node) => (getComputedStyle(node).display === 'none' ? '' : node.style.transform)).join('');
  const paste = async (html, words) => {
    const data = new DataTransfer();
    data.setData('text/plain', words);
    if (html) data.setData('text/html', html);
    const chosen = copied();
    await until(() => !squeeze(editor().textContent) && (!chosen || !caret()), 500, 5);
    await sleep(30);
    const before = caret();
    editor().focus({ preventScroll: true });
    editor().dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true, composed: true }));
    await until(() => caret() !== before, 2500, 5);
    changes();
    await sleep(40);
  };
  // Blocks leave a blank line behind the caret, as an item when they stand in a list: it is taken out.
  const tidy = async () => {
    for (let step = 0; step < 6; step += 1) {
      press('Shift+ArrowLeft');
      const before = copied();
      if (before) press('ArrowRight');
      if (squeeze(before)) return;
      press('Backspace');
      changes();
      await sleep(30);
    }
  };
  // The text as it is now, when it is what it should be. Words that are only suggested to go still stand there.
  const settled = (should) => {
    const next = read();
    if (squeeze(next.words) !== squeeze(should) || next.looks === now.looks) throw new Error(way() ? 'Docs did not take the text as it was given' : 'this account may only read the document');
    now = next;
  };
  // What the toolbar says of the place of the caret, or of what is selected.
  const pressed = (...buttons) => buttons.some((name) => (document.getElementById(`${name}Button`) || document.body).getAttribute('aria-pressed') === 'true');
  const inList = () => pressed('addBullet', 'addNumberedBullet', 'addChecklist');
  const worn = (style) => {
    if (style === 'bullets') return pressed('addBullet');
    if (style === 'numbers') return pressed('addNumberedBullet');
    if (style !== 'normal' && !style.startsWith('heading')) return pressed(style);
    const level = ((document.getElementById('headingStyleSelect') || { innerText: '' }).innerText.match(/\d/) || [''])[0];
    return level === style.replace(/\D/g, '');
  };

  // Everything back as it was at `then`.
  const undone = async (then) => {
    for (let step = 0; step < 120; step += 1) {
      now = read();
      if (now.words === then.words && now.looks === then.looks) return true;
      press(keys.undo);
      await sleep(40);
    }
    return false;
  };

  const lines = [];
  const touched = (from, to) => lines.push(...now.words.slice(...paragraph(from, to)).split('\n').map(squeeze).filter(Boolean));

  // Every place at once, through Docs' own dialog for it: whether it did just that. Its fields and buttons are known by their order.
  const exchange = async (edit, found) => {
    const words = now.words.slice(...found[0]);
    if (found.length < 3 || /\n/.test(words + edit.words) || found.some((place) => now.words.slice(...place) !== words)) return false;
    press(keys.start);
    press(keys.exchange);
    const dialog = () => field() && field().closest('[role="dialog"]');
    const boxes = () => (dialog() ? [...dialog().querySelectorAll('input:not([type="checkbox"])')] : []);
    if (!(await until(() => boxes().length === 2, 4000, 20))) return false;
    const [asked, first] = [dialog(), field()];
    const exact = asked.querySelector('input[type="checkbox"]');
    if (exact && !exact.checked) exact.click();
    for (const [at, given] of [words, edit.words].entries()) fill(boxes()[at], given);
    const button = () => [...asked.querySelectorAll('button:not([aria-label])')][1];
    await sleep(500);
    changes();
    if (button() && (await until(() => !button().disabled, 1500, 30))) button().click();
    const should = squeeze(now.words.split(words).join(`${edit.words}${argument.suggest ? words : ''}`));
    const done = await until(() => squeeze(read().words) === should, 3000, 60);
    press('Escape', 1, first);
    await sleep(60);
    if (!done) {
      const before = now;
      if (!(await undone(before))) throw new Error('Docs did not change every place');
      return false;
    }
    now = read();
    let from = 0;
    for (const [at] of found) {
      const place = at + from;
      from += edit.words.length + (argument.suggest ? words.length : 0) - words.length;
      touched(place, place + edit.words.length);
    }
    return true;
  };
  const replace = async (edit) => {
    const found = edit.all ? places(edit.find) : [one(edit.find)];
    if (!found.length) one(edit.find);
    if (await exchange(edit, found)) return found.length;
    // From the last to the first: the places before stay where they are.
    for (const [first, end] of found.reverse()) {
      if (late()) throw new Error('it takes too long: give fewer changes in one call');
      let [from, to, words] = [first, end, edit.words];
      // Blanks at the ends of the words that were asked for are part of them.
      if (/^\s/.test(edit.find) && /[ \t]/.test(now.words[from - 1])) from -= 1;
      if (/\s$/.test(edit.find) && /[ \t]/.test(now.words[to])) to += 1;
      // Docs drops the blanks at the ends of what is pasted, so the letters beside them go along.
      while (/^[ \t]/.test(words) && from > 0 && now.words[from - 1] !== '\n') words = now.words[(from -= 1)] + words;
      while (/[ \t]$/.test(words) && to < now.words.length && now.words[to] !== '\n') words += now.words[(to += 1) - 1];
      const [head, old, tail] = [now.words.slice(0, from), now.words.slice(from, to), now.words.slice(to)];
      await reach(from, to);
      if (words) await paste('', words);
      else {
        // A paragraph that goes whole takes its end with it, and leaves no blank line; the last of the document, or of a cell of a
        // table, takes the end of the one before.
        const whole = paragraph(from, to).join() === [from, to].join();
        const stands = () => squeeze(copied()) === squeeze(old);
        if (whole) press('Shift+ArrowRight');
        if (whole && (!bare(tail) || !stands())) {
          press('ArrowLeft');
          press('ArrowRight', old.length);
          press('Shift+ArrowLeft', old.length + 1);
          if (!stands()) await reach(from, to);
        }
        press('Backspace');
        changes();
      }
      settled(`${head}${words}${argument.suggest ? old : ''}${tail}`);
      if (words) touched(from, from + words.length);
    }
    return found.length;
  };

  const insert = async (edit) => {
    let at = bare(now.words).length;
    if (edit.at === 'end') {
      // An empty last line takes the text; else it gets a line of its own.
      press(keys.end);
      press('Shift+ArrowLeft');
      const before = copied();
      if (before) press('ArrowRight');
      if (squeeze(before)) press('Enter');
    } else {
      const [from, to] = paragraph(...one(edit.find));
      if (edit.at === 'after') {
        await reach(Math.max(from, to - 40), to);
        press('ArrowRight');
        press('Enter');
        at = to;
      } else {
        await reach(from, Math.min(to, from + 40));
        press('ArrowLeft');
        press('Enter');
        press('ArrowLeft');
        at = from;
      }
    }
    await sleep(60);
    for (let level = 0; level < 9 && !edit.list && inList(); level += 1) {
      press('Enter');
      await sleep(60);
    }
    press(keys.normal);
    const [head, tail] = [now.words.slice(0, at), now.words.slice(at)];
    await paste(edit.html, edit.plain);
    if (edit.html && !/<(\/table|hr)>$/.test(edit.html)) await tidy();
    settled(`${head} ${edit.words} ${tail}`);
    const from = now.words.indexOf(edit.words.split(' ')[0], at);
    touched(from, Math.max(from, now.words.length - tail.length - 1));
    return 1;
  };

  const dress = async (edit) => {
    const found = edit.all ? places(edit.find) : [one(edit.find)];
    if (!found.length) one(edit.find);
    for (const [from, to] of found) {
      for (const style of edit.styles) {
        await reach(from, to);
        await sleep(60);
        if (worn(style)) continue;
        press(keys[style]);
        changes();
        if (!(await until(() => worn(style), 1500, 30))) throw new Error(`Docs did not make ${brief(edit.find)} ${style}`);
      }
      touched(from, to);
    }
    now = read();
    return found.length;
  };

  // The answers of Docs' server to what its editor sent it.
  const answers = [];
  const heard = new PerformanceObserver((list) => answers.push(...list.getEntries().filter((one) => /\/save$/.test(new URL(one.name).pathname))));
  heard.observe({ type: 'resource' });

  const found = now;
  let made = 0;
  let kept = false;
  try {
    for (const [at, edit] of argument.edits.entries()) {
      try {
        if (late()) throw new Error('it takes too long: give fewer changes in one call');
        made += await { replace, insert, dress }[edit.op](edit);
      } catch (error) {
        const why = `${argument.edits.length > 1 ? `change ${at + 1} of ${argument.edits.length}: ` : ''}${error.message}`;
        return stopped((await undone(found)) ? `${not}: ${why}.` : `The document may hold part of the changes, which could not be undone: ${why}. Read it before anything else.`);
      }
    }
    kept = await until(() => answers.some((one) => one.startTime >= changed && one.responseStatus === 200), 7000, 50);
  } finally {
    window.sidEditing = 0;
    heard.disconnect();
  }
  return { changes: made, kept, lines: [...new Set(lines)], text: now.words.slice(0, 8000) };
}
