// The editor's scripts on a small stand-in of Slides: slides with boxes, a list of them and a caret, keys that move about in them, a
// copy that hands out what is selected in Slides' own words, and a paste that lands a moment later.
// node --test src/skillset/google_slides/editor.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import vm from 'node:vm';

const [editor, record] = await Promise.all(['./editor.js', './record.js'].map((name) => readFile(new URL(name, import.meta.url), 'utf8')));
const script = `async (argument) => (\n${editor}\n)(argument, (\n${record}\n)())`;
const PLACES = { TITLE: [4, 13], TITLE_AND_BODY: [15, 1], TITLE_ONLY: [15] };

const box = (id, place, words = '', marks = words.split('\n').map(() => ['', 0])) => ({ id, place, words, marks, bold: [] });
const slide = (id, layout, texts, notes = '') => ({ id, layout, boxes: PLACES[layout].map((place, at) => box(`${id}_${at}`, place, ...[texts[at] || []].flat(1).slice(0, 2))), notes: box(`${id}:notes_1`, 1, notes) });

function deck(slides, { may = true, saves = 200, notice = false } = {}) {
  let time = 0;
  const due = [];
  const later = (run, ms) => due.push([time + ms, run]);
  let now = { slides, made: 0 };
  const past = [];
  const view = { on: 'list', at: 0, all: false, box: -1, from: 0, to: 0, held: notice };
  let hears = () => {};
  const change = (run) => {
    if (!may) return;
    past.push(JSON.stringify(now));
    run();
    later(() => hears([{ name: 'https://docs.google.com/presentation/d/some-id/save?id=1', startTime: time, responseStatus: saves }]), 300);
  };
  const here = () => now.slides[view.at];
  const own = () => (view.on === 'notes' ? here().notes : here().boxes[view.box]);
  const ends = () => [Math.min(view.from, view.to), Math.max(view.from, view.to)];
  const at = (place) => { view.from = view.to = Math.max(0, Math.min(own().words.length, place)); };
  const lineOf = (place) => own().words.slice(0, place).split('\n').length - 1;
  const startOf = (place) => own().words.lastIndexOf('\n', place - 1) + 1;
  const writing = () => view.on === 'text' || view.on === 'notes';
  const put = (words) => {
    const [from, to] = ends();
    const it = own();
    const [first, last] = [lineOf(from), lineOf(to)];
    // A line that goes whole, its end with it, leaves the mark of the next one; lines that are joined keep that of the first.
    const whole = !words && from === startOf(from) && it.words[to - 1] === '\n';
    it.marks.splice(whole ? first : first + 1, last - first, ...words.split('\n').slice(1).map(() => [...it.marks[first]]));
    it.words = it.words.slice(0, from) + words + it.words.slice(to);
    it.bold = it.bold.filter(([start]) => start < from);
    at(from + words.length);
  };
  const toggle = (kind) => change(() => {
    const [first, last] = ends().map(lineOf);
    const some = own().marks.slice(first, last + 1);
    const on = !some.every(([mark]) => mark === kind);
    some.forEach((mark) => { mark[0] = on ? kind : ''; if (!on) mark[1] = 0; });
  });
  const level = (more) => change(() => { own().marks[lineOf(view.to)][1] += more; });
  const move = (by) => change(() => { const [one] = now.slides.splice(view.at, 1); view.at += by; now.slides.splice(view.at, 0, one); });
  const up = () => (view.to === startOf(view.to) ? startOf(view.to - 1) : startOf(view.to));
  const keys = {
    'Meta+Alt+Shift+f': () => { view.on = 'list'; view.all = false; },
    'Meta+Alt+Shift+c': () => { view.on = 'boxes'; view.box = -1; },
    'Meta+Alt+Shift+s': () => { view.on = 'notes'; at(0); },
    Home: () => { view.at = 0; view.all = false; },
    ArrowDown: () => { view.at = Math.min(now.slides.length - 1, view.at + 1); },
    'Meta+a': () => { if (writing()) { view.from = 0; view.to = own().words.length; } else view.all = true; },
    'Meta+ArrowUp': () => view.on === 'list' && view.at > 0 && move(-1),
    'Meta+ArrowDown': () => view.on === 'list' && view.at < now.slides.length - 1 && move(1),
    Tab: () => { if (view.on === 'boxes') view.box = (view.box + 1) % here().boxes.length; else if (writing()) level(1); },
    'Shift+Tab': () => writing() && level(-1),
    Enter: () => { if (view.on === 'boxes') { view.on = 'text'; at(0); } else if (writing()) change(() => put('\n')); },
    ArrowRight: () => at(view.from === view.to ? view.to + 1 : ends()[1]),
    ArrowLeft: () => at(view.from === view.to ? view.to - 1 : ends()[0]),
    'Shift+ArrowRight': () => { view.to = Math.min(own().words.length, view.to + 1); },
    'Alt+ArrowUp': () => at(up()),
    'Alt+Shift+ArrowUp': () => { view.to = up(); },
    'Meta+Shift+8': () => toggle('point'),
    'Meta+Shift+7': () => toggle('number'),
    'Meta+b': () => change(() => own().bold.push(ends())),
    'Meta+z': () => { if (past.length) { now = JSON.parse(past.pop()); view.at = Math.min(view.at, now.slides.length - 1); view.on = 'list'; } },
    Backspace: () => change(() => { if (view.on === 'list') { now.slides.splice(view.at, 1); view.at = Math.max(0, view.at - 1); } else put(''); }),
    'Control+m': () => change(() => { now.made += 1; const made = slide(`new${now.made}`, here().layout, []); now.slides.splice(view.at + 1, 0, made); view.at += 1; }),
  };
  const commands = (it, on) => [
    [3, it.id, 108, [], [44, 0, 54, it.place, 55, 0], on],
    ...(it.words ? [[15, it.id, null, 0, it.words]] : []),
    [41, it.id, null, 'numbers', [0, [36, '%0.'], []]],
    ...it.marks.flatMap(([mark, deep], line) => { const end = it.words.split('\n').slice(0, line + 1).join('\n').length; return mark ? [[17, it.id, null, end, end + 1, [], [18, deep, 27, mark === 'number' ? 'numbers' : 'points']]] : []; }),
    ...it.bold.map(([from, to]) => [17, it.id, null, from, to, [], [0, 1]]),
  ];
  const page = (one) => [[12, one.id, 0, 0, [1, 'm1', 2, one.layout]], ...one.boxes.flatMap((it) => commands(it, one.id)), ...commands(one.notes, `${one.id}:notes`)];
  const thumb = { getBoundingClientRect: () => ({ left: 0, top: 0, width: 9 }), dispatchEvent: () => { view.held = false; } };
  const target = {
    textContent: '',
    focus() {},
    dispatchEvent(event) {
      if (view.held) return;
      if (event.type === 'keydown') {
        const held = [['Meta', event.metaKey], ['Control', event.ctrlKey], ['Alt', event.altKey], ['Shift', event.shiftKey]].filter(([, down]) => down).map(([name]) => name);
        (keys[[...held, event.key].join('+')] || (() => {}))();
      }
      const give = (kind, held) => event.clipboardData.setData(`application/x-vnd.google-docs-${kind}+wrapped`, JSON.stringify({ data: JSON.stringify(held) }));
      if (event.type === 'copy') {
        if (view.on === 'list') give('drawings-page', { unresolvedCommands: (view.all ? now.slides : [here()]).flatMap(page) });
        else if (view.on === 'boxes' && own()) give('drawings-object', { unresolved: commands(own(), '') });
        else if (writing() && view.from !== view.to) event.clipboardData.setData('text/plain', own().words.slice(...ends()) + (ends()[1] === own().words.length ? '\n' : ''));
      }
      if (event.type === 'paste') later(() => change(() => put(event.clipboardData.getData('text/plain'))), 25);
    },
  };
  const frame = { contentDocument: { querySelector: () => target } };
  const shown = () => (writing() ? [{ id: `editor-${own().id}-paragraph-0`, textContent: own().words }] : []);
  class Fields { constructor(type, init) { Object.assign(this, init, { type }); } }
  const run = vm.runInNewContext(`(${script})`, {
    document: {
      querySelector: () => frame,
      querySelectorAll: (what) => (what.startsWith('.punch-filmstrip') ? now.slides.map(() => thumb) : what.startsWith('[id') ? shown() : []),
      get activeElement() { return view.held ? {} : frame; },
    },
    location: new URL('https://docs.google.com/presentation/d/some-id/edit'),
    navigator: { platform: 'MacIntel' },
    performance: { now: () => time },
    setTimeout(done, ms) { time += ms; due.sort((a, b) => a[0] - b[0]); while (due.length && due[0][0] <= time) due.shift()[1](); done(); },
    KeyboardEvent: Fields, ClipboardEvent: Fields, MouseEvent: Fields, InputEvent: Fields,
    DataTransfer: class { constructor() { this.held = {}; } get types() { return Object.keys(this.held); } setData(kind, data) { this.held[kind] = data; } getData(kind) { return this.held[kind] || ''; } },
    PerformanceObserver: class { constructor(run) { this.run = run; } observe() { hears = (entries) => this.run({ getEntries: () => entries }); } disconnect() { hears = () => {}; } },
    URL, Intl, window: {},
  });
  const lines = (it) => it.words.split('\n').map((line, n) => `${'  '.repeat(it.marks[n][1])}${{ point: '- ', number: '1. ' }[it.marks[n][0]] || ''}${line}`);
  return {
    edit: (edits) => run({ slides: now.slides.map(({ id }) => id), edits }),
    text: () => now.slides.map((one) => [one.id, ...one.boxes.map((it) => lines(it).join('\n')), ...(one.notes.words ? [`(${one.notes.words})`] : [])].join(' | ')),
    bold: (id) => now.slides.flatMap((one) => one.boxes).filter((it) => it.id === id).flatMap((it) => it.bold.map((place) => it.words.slice(...place))),
  };
}

const plan = () => [slide('a', 'TITLE', ['Plan', 'for March']), slide('b', 'TITLE_AND_BODY', ['Goal', ['Ten customers\nfrom partners\nLow cost', [['point', 0], ['point', 1], ['point', 0]]]], 'Say thanks.'), slide('c', 'TITLE_ONLY', ['The end'])];
const words = (text, ...marks) => ({ words: text, marks: marks.length ? marks : text.split('\n').map(() => ['', 0]) });

test("Slides' record of its slides is read", () => {
  const { read, fits, places } = vm.runInNewContext(`(${record})`, {})();
  const slides = read([
    [12, 'p2', 0, 0, [1, 'p7', 2, 'TITLE_AND_BODY']], [3, 'p2_i2', 108, [2.7], [14, 0, 163, 1, 53, [1828, 3657], 54, 15, 55, 0], 'p2'], [15, 'p2_i2', null, 0, 'Goal'],
    [3, 'p2_i3', 108, [2.7], [14, 0, 54, 1, 55, 0], 'p2'], [15, 'p2_i3', null, 0, 'One\nTwo\nThree'], [41, 'p2_i3', null, 'k1', [0, [13, 36], []]], [41, 'p2_i3', null, 'k2', [0, [36, '%0.'], []]],
    [17, 'p2_i3', null, 3, 4, [], [27, 'k1']], [17, 'p2_i3', null, 7, 8, [], [18, 1, 27, 'k1']], [17, 'p2_i3', null, 13, 14, [], [27, 'k2']], [17, 'p2_i3', null, 0, 3, [], [0, 1]], [17, 'p2_i3', null, 4, 7, [], [8, 'https://example.com/a']],
    [22, 'p2_i4', [1, 1], [2, 2, 2], [], [], 'p2'], [15, 'p2_i4', [1, 2], 0, 'Cell'], [3, 'n1', 108, [], [54, 1], 'p2:notes'], [15, 'n1', null, 0, 'Say it.'],
    [12, 'p3', 0, 0, [2, 'TITLE_ONLY']], [3, 'p3_i2', 108, [], [54, 15], 'p3'],
  ]);
  const plain = (value) => JSON.parse(JSON.stringify(value));
  assert.deepEqual(plain(slides[0].boxes[1].texts), [{ cell: null, words: 'One\nTwo\nThree', marks: [['point', 0], ['point', 1], ['number', 0]], looks: [[0, 3, 'bold'], [4, 7, 'link', 'https://example.com/a']] }]);
  assert.deepEqual([slides[0].boxes[2].columns, plain(slides[0].boxes[2].texts[0].cell), slides[0].notes.texts[0].words, slides[1].layout], [3, [1, 2], 'Say it.', 'TITLE_ONLY']);
  assert.deepEqual([fits(slides[0], 'points'), fits(slides[0], 'alone'), fits(slides[1], 'alone')], [true, false, true]);
  assert.deepEqual([places(slides, '- One  Two').length, places(slides, 'cell').length, places(slides, 'Cell')[0].box.id], [1, 0, 'p2_i4']);
});

test('one call changes words, points and notes, and makes, moves and takes out slides', async () => {
  const slides = deck(plan());
  const done = await slides.edit([
    { op: 'replace', find: 'Ten customers', words: 'Twenty' },
    { op: 'replace', find: 'from partners', words: '' },
    { op: 'change', slide: 'b', more: true, title: words('Goals'), text: { ...words('Ask Bo\nsoon', ['same', 0], ['point', 1]), looks: [] }, notes: words('Say hello.') },
    { op: 'add', after: 'b', slides: [{ kind: 'points', title: words('Risks'), text: { ...words('Late\nFirst\nSecond\nA line', ['point', 0], ['number', 0], ['number', 1], ['', 0]), looks: [[0, 4, 'bold']] }, notes: words('') }, { kind: 'opening', title: words('Part two'), text: words(''), notes: words('') }] },
    { op: 'move', slide: 'c', to: 1 },
    { op: 'remove', slide: 'a' },
  ]);
  assert.equal(done.failed, undefined);
  assert.deepEqual(slides.text(), ['c | The end', 'b | Goals | - Twenty\n- Low cost\n- Ask Bo\n  - soon | (Say hello.)', 'new1 | Risks | - Late\n1. First\n  1. Second\nA line', 'new2 | Part two | ']);
  assert.deepEqual([done.kept, done.changes, [...done.slides], [...done.touched].map(({ id }) => id)], [true, 7, ['c', 'b', 'new1', 'new2'], ['c', 'b', 'new1', 'new2']]);
  assert.deepEqual(slides.bold('new1_1'), ['Late']);
});

test('when one change cannot be made, none is', async () => {
  for (const [wrong, why] of [
    [{ op: 'replace', find: 'Tuesday', words: 'x' }, /change 2 of 2: "Tuesday" does not stand in the presentation/],
    [{ op: 'replace', find: 'a', words: 'x' }, /"a" stands in the presentation 4 times \(slide 1, 2\)/],
    [{ op: 'change', slide: 'c', text: words('x') }, /slide 3 has no box for text in its layout/],
    [{ op: 'add', slides: [{ kind: 'points', title: words('A'), text: words('b'), notes: words('') }, { kind: 'none' }] }, /./],
  ]) {
    const slides = deck(plan());
    const before = slides.text();
    const done = await slides.edit([{ op: 'change', slide: 'b', title: words('Other'), text: { ...words('x\ny', ['number', 0], ['', 0]), looks: [[0, 1, 'bold']] } }, wrong]);
    assert.match(done.failed, /^Nothing was changed: change 2 of 2: /);
    assert.match(done.failed, why);
    assert.deepEqual(slides.text(), before);
  }
  const read = deck(plan(), { may: false });
  for (const edit of [{ op: 'replace', find: 'Goal', words: 'x' }, { op: 'remove', slide: 'a' }, { op: 'add', slides: [{ kind: 'alone', title: words('A'), text: words(''), notes: words('') }] }]) {
    assert.match((await read.edit([edit])).failed, /^Nothing was changed: this account may only read the presentation/);
  }
});

test('a notice that holds the keys is no hindrance, and a change the server did not take is not said to be kept', async () => {
  const slides = deck(plan(), { notice: true });
  assert.equal((await slides.edit([{ op: 'replace', find: 'a', words: 'A', slide: 'b', all: true }])).changes, 4);
  assert.match(slides.text()[1], /from pArtners/);
  assert.equal((await deck(plan(), { saves: 503 }).edit([{ op: 'remove', slide: 'c' }])).kept, false);
});
