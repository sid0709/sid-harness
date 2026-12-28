// The editor's script on a small stand-in of Docs: a text with a caret and a selection, keys that move them, a copy that hands out
// what is selected (and leaves it in Docs' box for a moment), and a paste that is taken out of that box a moment later.
// node --test src/skillset/google_docs/editor.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import vm from 'node:vm';

const script = await readFile(new URL('./editor.js', import.meta.url), 'utf8');
const SLICE = 'application/x-vnd.google-docs-document-slice-clip+wrapped';

function docs(text, { may = 'edit-mode', loads = 0, takes = () => true, saves = 200 } = {}) {
  let time = 0;
  const due = [];
  const later = (run, ms) => due.push([time + ms, run]);
  const now = { text, from: 0, to: 0, bold: '' };
  const past = [];
  // Docs' server is sent what was changed a moment later, and answers.
  let hears = () => {};
  const send = () => later(() => hears([{ name: 'https://docs.google.com/document/d/some-id/save?id=1', startTime: time, responseStatus: saves }]), 700);
  const ends = () => [Math.min(now.from, now.to), Math.max(now.from, now.to)];
  const at = (place) => { now.from = now.to = Math.max(0, Math.min(now.text.length, place)); };
  const put = (words) => {
    const [from, to] = ends();
    past.push({ text: now.text, bold: now.bold });
    now.text = now.text.slice(0, from) + words + now.text.slice(to);
    at(from + words.length);
    send();
  };
  const chosen = () => now.text.slice(...ends());
  const paragraphEnd = (place) => { const end = now.text.indexOf('\n', place); return end < 0 ? now.text.length : end; };
  const keys = {
    'Meta+a': () => { now.from = 0; now.to = now.text.length; },
    'Meta+ArrowUp': () => at(0),
    'Meta+ArrowDown': () => at(now.text.length),
    'Shift+Meta+ArrowUp': () => { now.from = ends()[1]; now.to = 0; },
    'Alt+ArrowDown': () => at(now.text[now.to] === '\n' ? paragraphEnd(now.to + 1) : paragraphEnd(now.to)),
    ArrowRight: () => at(chosen() ? ends()[1] : now.to + 1),
    ArrowLeft: () => at(chosen() ? ends()[0] : now.to - 1),
    'Shift+ArrowRight': () => { now.to = Math.min(now.text.length, now.to + 1); },
    'Shift+ArrowLeft': () => { now.to = Math.max(0, now.to - 1); },
    Enter: () => put('\n'),
    Backspace: () => { if (!chosen()) now.from = Math.max(0, now.to - 1); put(''); },
    'Meta+z': () => { const back = past.pop(); if (back) { Object.assign(now, back); at(0); } },
    'Meta+b': () => { past.push({ text: now.text, bold: now.bold }); now.bold = chosen(); send(); },
    'Meta+Alt+Shift+x': () => { if (may !== 'view-mode') may = 'suggest-mode'; },
  };
  const box = {
    textContent: '',
    focus() {},
    dispatchEvent(event) {
      if (event.type === 'keydown') {
        const held = [['Shift', event.shiftKey], ['Meta', event.metaKey], ['Alt', event.altKey]].filter(([, down]) => down).map(([name]) => name);
        const combo = [...held, event.key].join('+').replace('Shift+Meta+Alt', 'Meta+Alt+Shift').replace('Meta+Alt+Shift', 'Meta+Alt+Shift');
        (keys[combo] || (() => {}))();
      }
      if (event.type === 'copy' && time >= loads && chosen()) {
        const whole = chosen().length === now.text.length;
        event.clipboardData.setData('text/plain', chosen() + (whole ? '\n' : ''));
        event.clipboardData.setData(SLICE, JSON.stringify({ data: `${chosen()} ${now.bold}`, edi: Math.random() }));
        box.textContent = chosen();
        later(() => { box.textContent = ''; }, 5);
      }
      if (event.type === 'paste') {
        const words = event.clipboardData.getData('text/plain');
        if (takes(words)) later(() => put(box.textContent || words), 12);
      }
    },
  };
  const caret = { style: { get transform() { return `translate(${now.to}px)`; } } };
  class Fields { constructor(type, init) { Object.assign(this, init, { type }); } }
  const document = {
    querySelector: (what) => (what.startsWith('iframe') ? { contentDocument: { querySelector: () => box } } : what.includes('mode-switcher') ? (may ? { className: `button ${may}` } : null) : null),
    querySelectorAll: () => [caret],
    getElementById: (id) => (id === 'boldButton' ? { getAttribute: () => String(!!now.bold && now.bold === chosen()) } : { getAttribute: () => 'false', innerText: '' }),
    body: { getAttribute: () => null },
    activeElement: null,
  };
  const run = vm.runInNewContext(`(${script})`, {
    document,
    location: new URL('https://docs.google.com/document/d/some-id/edit'),
    navigator: { platform: 'MacIntel' },
    performance: { now: () => time },
    setTimeout(done, ms) { time += ms; due.sort((a, b) => a[0] - b[0]); while (due.length && due[0][0] <= time) due.shift()[1](); done(); },
    getComputedStyle: () => ({ display: chosen() ? 'none' : 'block' }),
    KeyboardEvent: Fields, ClipboardEvent: Fields, InputEvent: Fields,
    DataTransfer: class { constructor() { this.held = {}; } setData(kind, data) { this.held[kind] = data; } getData(kind) { return this.held[kind] || ''; } },
    PerformanceObserver: class { constructor(run) { this.run = run; } observe() { hears = (entries) => this.run({ getEntries: () => entries }); } disconnect() { hears = () => {}; } },
    URL,
    window: {},
  });
  return { now, edit: (edits, more = {}) => run({ last: '', ...more, edits }) };
}

const PLAN = 'Plan\nWe meet on Monday, as "always".\nOne\nTwo\n\nThe end.';

test('words are changed where they stand, and lines come after, before and at the end', async () => {
  const doc = docs(PLAN);
  const done = await doc.edit([
    { op: 'replace', find: 'Monday', words: 'Friday' },
    { op: 'insert', at: 'after', find: '* Two', html: '', plain: 'Three\nFour', words: 'Three Four' },
    { op: 'insert', at: 'before', find: 'One', html: '', plain: 'Zero', words: 'Zero' },
    { op: 'insert', at: 'end', html: '', plain: 'Bye.', words: 'Bye.' },
    { op: 'replace', find: 'as \u201calways\u201d', words: 'at last' },
    { op: 'dress', find: 'Plan', styles: ['bold'] },
  ], { last: 'The end.' });
  assert.equal(doc.now.text, 'Plan\nWe meet on Friday, at last.\nZero\nOne\nTwo\nThree\nFour\n\nThe end.\nBye.');
  assert.deepEqual([done.kept, done.text.length > 0], [true, true], 'its server took what was changed');
  assert.deepEqual([done.changes, [...done.lines], doc.now.bold], [6, ['We meet on Friday, as "always".', 'Three', 'Four', 'Zero', 'Bye.', 'We meet on Friday, at last.', 'Plan'], 'Plan']);
});

test('a line that goes leaves no blank one, and blanks at the ends of the new words are kept', async () => {
  const doc = docs(PLAN);
  await doc.edit([{ op: 'replace', find: 'One', words: '' }, { op: 'replace', find: 'The end.', words: '' }, { op: 'replace', find: ' on Monday', words: ' again on Monday ' }]);
  assert.equal(doc.now.text, 'Plan\nWe meet again on Monday , as "always".\nTwo\n');
});

test('when one change cannot be made, none is', async () => {
  for (const [wrong, why] of [
    [{ op: 'replace', find: 'Tuesday', words: 'x' }, /change 2 of 2: "Tuesday" does not stand in the document/],
    [{ op: 'replace', find: 'n', words: 'x' }, /"n" stands in the document \d+ times/],
  ]) {
    const doc = docs(PLAN);
    const done = await doc.edit([{ op: 'replace', find: 'Monday', words: 'Friday' }, wrong]);
    assert.match(done.failed, /^Nothing was changed: /);
    assert.match(done.failed, why);
    assert.equal(doc.now.text, PLAN);
  }
  // A paste that Docs drops, and one it makes something else of.
  const read = docs(PLAN, { may: '', takes: () => false });
  assert.equal((await read.edit([{ op: 'replace', find: 'Monday', words: 'Friday' }])).failed, 'Nothing was changed: this account may only read the document.');
  assert.equal(read.now.text, PLAN);
});

test('a change the server did not take is not said to be kept', async () => {
  const done = await docs(PLAN, { saves: 503 }).edit([{ op: 'replace', find: 'Monday', words: 'Friday' }]);
  assert.deepEqual([done.changes, done.kept], [1, false]);
});

test('every place is changed when all are meant, and a paste is never read out of a copy', async () => {
  const doc = docs('a cat, a dog and a cat\nthe cat');
  const done = await doc.edit([{ op: 'replace', find: 'cat', words: 'cow', all: true }]);
  assert.deepEqual([done.changes, doc.now.text], [3, 'a cow, a dog and a cow\nthe cow']);
});

test('a document that is still loading is waited for, and one that may only be read is told', async () => {
  const slow = docs(PLAN, { loads: 3000 });
  assert.equal((await slow.edit([{ op: 'replace', find: 'Monday', words: 'Friday' }], { last: 'The end.' })).changes, 1);
  const never = docs(PLAN, { loads: 1e9 });
  assert.match((await never.edit([{ op: 'replace', find: 'Monday', words: 'Friday' }])).failed, /did not open the document in time/);
  const closed = docs(PLAN, { may: 'view-mode' });
  for (let again = 0; again < 2; again += 1) assert.match((await closed.edit([{ op: 'replace', find: 'Monday', words: 'x' }], { suggest: true })).failed, /may not suggest changes/, 'the page is free again after a call that stopped early');
});
