import assert from 'node:assert/strict';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

import {script} from './page_script.mjs';

test('a link covered by another control has a destination but no click point', () => {
    // The target keeps its box and DOM identity while a header covers it.
    let headerBottom = 70;
    const header = {};
    const document = {
        activeElement: null,
        elementFromPoint: (_x, y) => y < headerBottom ? header : link,
    };
    const window = {document};
    document.defaultView = window;
    const link = {
        ownerDocument: document,
        isConnected: true,
        nodeType: 1,
        localName: 'a',
        href: 'https://source.example/details',
        innerText: 'Specifications',
        getRootNode: () => document,
        getBoundingClientRect: () => ({x: 20, y: 10, width: 160, height: 60}),
        getAttribute: () => null,
        hasAttribute: name => name === 'href',
        matches: () => false,
        contains: node => node === link,
    };
    const inspect = runInNewContext(`(${script})`, {
        document, window, innerWidth: 600, innerHeight: 300,
        Node: {ELEMENT_NODE: 1}, sidNodes: [null, link],
    });

    const covered = inspect('target', [1, true]);
    assert.equal(covered.covered, true);
    assert.equal(covered.x, undefined);
    assert.equal(covered.href, link.href);

    headerBottom = 45;
    const exposedEdge = inspect('target', [1, true]);
    assert.equal(exposedEdge.covered, undefined);
    assert.equal(document.elementFromPoint(exposedEdge.x, exposedEdge.y), link);
    assert(exposedEdge.y >= headerBottom && exposedEdge.y < 70);
});

test('a control says it is disabled where a click cannot do anything, also when the pointer goes through it', () => {
    let reached = true, marks = [];
    const document = {activeElement: null, elementFromPoint: () => reached ? button : {}};
    const window = {document};
    document.defaultView = window;
    const button = {
        ownerDocument: document, isConnected: true, nodeType: 1, localName: 'button', type: 'submit', innerText: 'Send',
        getRootNode: () => document,
        getBoundingClientRect: () => ({x: 20, y: 10, width: 160, height: 60}),
        getAttribute: () => null, hasAttribute: () => false,
        matches: asked => marks.some(mark => asked.split(',').includes(mark)),
        contains: node => node === button,
    };
    const inspect = runInNewContext(`(${script})`, {
        document, window, innerWidth: 600, innerHeight: 300, Node: {ELEMENT_NODE: 1}, sidNodes: [null, button],
    });
    const told = () => {
        const {x, covered, disabled} = inspect('target', [1, true]);
        return {point: x !== undefined, covered: !!covered, disabled: !!disabled};
    };
    assert.deepEqual(told(), {point: true, covered: false, disabled: false});
    marks = [':disabled'];
    assert.deepEqual(told(), {point: true, covered: false, disabled: true});
    reached = false;
    assert.deepEqual(told(), {point: false, covered: true, disabled: true});
    marks = ['[aria-disabled=true]'];
    assert.deepEqual(told(), {point: false, covered: true, disabled: true});
    reached = true;
    assert.deepEqual(told(), {point: true, covered: false, disabled: false}, 'the page may answer a click on one only marked as disabled');
    marks = [];
    reached = false;
    assert.deepEqual(told(), {point: false, covered: true, disabled: false});
});

test('paste replaces only the identified, focused field and verifies its value', async () => {
    let selected = false;
    const editor = {
        localName: 'input',
        type: 'text',
        isConnected: true,
        value: 'Old title',
        getRootNode: () => document,
        getAttribute: name => name === 'aria-label' ? 'Title' : null,
        hasAttribute: () => false,
        select: () => { selected = true; },
        dispatchEvent: () => true,
    };
    const document = {
        activeElement: editor,
        getSelection: () => null,
        createElement: localName => ({
            localName,
            children: [],
            append(node) { this.children.push(node); },
        }),
        execCommand(command, _show, value) {
            assert.equal(command, 'insertText');
            assert.equal(selected, true);
            editor.value = value;
        },
    };
    editor.ownerDocument = document;
    const paste = runInNewContext(`(${script})`, {
        document, window: {document}, sidNodes: [null, editor],
        DataTransfer: class { setData() {} },
        ClipboardEvent: class {},
        setTimeout: fn => fn(),
    });
    const result = await paste('paste', {
        target: {id: 1, role: 'textbox', name: 'Title'}, text: 'New title', table: [], replace: true,
    });
    assert.equal(result.ok, true);
    assert.equal(editor.value, 'New title');
    const denied = await paste('paste', {
        target: {id: 1, role: 'textbox', name: 'Other field'}, text: 'Wrong title', table: [], replace: true,
    });
    assert.equal(denied.ok, false);
    assert.equal(editor.value, 'New title');
});

test('a table paste uses the host\'s HTML and requires a rendered table on readback', async () => {
    let accepted = true;
    const rendered = [];
    const shownTable = {rows: [
        {cells: [{innerText: 'Item'}, {innerText: 'Price'}]},
        {cells: [{innerText: 'One'}, {innerText: '10'}]},
    ]};
    const surface = {
        innerText: '',
        querySelectorAll: () => rendered,
    };
    const editor = {
        isContentEditable: true,
        contains(node) { return node === this; },
        closest: () => surface,
        dispatchEvent(event) {
            assert.match(event.clipboardData.data.get('text/html'), /<table>/);
            assert.equal(event.clipboardData.data.get('text/plain'), 'Findings\nItem\tPrice\nOne\t10');
            surface.innerText += 'Findings Item Price One 10';
            if (accepted) rendered.push(shownTable);
            return false;
        },
    };
    const document = {activeElement: editor, getSelection: () => ({anchorNode: editor})};
    editor.ownerDocument = document;
    const paste = runInNewContext(`(${script})`, {
        document, window: {document},
        DataTransfer: class {
            data = new Map();
            setData(type, value) { this.data.set(type, value); }
        },
        ClipboardEvent: class { constructor(_, options) { Object.assign(this, options); } },
        setTimeout: fn => fn(),
    });
    const rows = [['Item', 'Price'], ['One', '10']];
    const contents = {
        text: 'Findings', table: rows, html: '<p>Findings</p><table><tbody><tr><th>Item</th></tr></tbody></table>',
        pieces: ['Findings'], tables: [rows],
    };
    assert.equal((await paste('paste', contents)).ok, true);
    accepted = false;
    assert.equal((await paste('paste', contents)).ok, false);
});

test('a paste that finds words selects them where the page holds them and is checked for them gone', async () => {
    const first = {data: 'Result: partly  done'};
    const second = {data: 'Started 09:56'};
    const surface = {get innerText() { return first.data + ' ' + second.data; }, querySelectorAll: () => []};
    let selected = null;
    const root = {
        isContentEditable: true,
        parentElement: {isContentEditable: false},
        closest: () => surface,
        focus() { document.activeElement = root; },
        dispatchEvent(event) {
            const [node, start, end] = selected;
            node.data = node.data.slice(0, start) + event.clipboardData.data.get('text/plain') + node.data.slice(end);
            return false;
        },
    };
    const document = {
        activeElement: null,
        querySelectorAll: selector => selector === '[contenteditable]' ? [root] : [],
        createTreeWalker: () => {
            const nodes = [first, second];
            return {nextNode: () => nodes.shift() || null};
        },
        createRange: () => {
            const range = {};
            range.setStart = (node, at) => { range.node = node; range.start = at; };
            range.setEnd = (_node, at) => { range.end = at; };
            return range;
        },
        getSelection: () => ({
            anchorNode: root,
            removeAllRanges() {},
            addRange(range) { selected = [range.node, range.start, range.end]; },
        }),
    };
    root.ownerDocument = document;
    const paste = runInNewContext(`(${script})`, {
        document, window: {document}, NodeFilter: {SHOW_TEXT: 4},
        DataTransfer: class {
            data = new Map();
            setData(type, value) { this.data.set(type, value); }
        },
        ClipboardEvent: class { constructor(_, options) { Object.assign(this, options); } },
        setTimeout: fn => fn(),
    });
    // The words are found with their spaces collapsed, and the paste takes their place.
    const done = await paste('paste', {find: 'partly done', text: 'done', html: '<p>done</p>', pieces: ['done']});
    assert.equal(done.ok, true, done.error);
    assert.equal(first.data, 'Result: done');
    const missing = await paste('paste', {find: 'not here', text: 'x', pieces: ['x']});
    assert.match(missing.error, /not on the page as written/);
    second.data = 'done and done';
    const twice = await paste('paste', {find: 'done', text: 'finished', pieces: ['finished']});
    assert.match(twice.error, /on the page 3 times/);
});

test('a paste finds words in the editors of frames and shadow roots, and selects them in their own document', async () => {
    const made = (selectors, extra = {}) => ({querySelectorAll: selector => selectors[selector] || [], ...extra});
    // A field in a shadow root of the page, and a frame whose body is the editor.
    const field = {
        localName: 'textarea', type: 'textarea', value: 'Dear Ann, see you', parentElement: null,
        focus() { document.activeElement = field; }, setSelectionRange(...range) { field.range = range; },
        dispatchEvent(event) {
            const [start, end] = field.range;
            field.value = field.value.slice(0, start) + event.clipboardData.data.get('text/plain') + field.value.slice(end);
            return false;
        },
    };
    const text = {data: 'Best wishes'};
    let selected = null;
    const inner = made({}, {
        activeElement: null,
        createTreeWalker: () => { const nodes = [text]; return {nextNode: () => nodes.shift() || null}; },
        createRange: () => ({
            setStart(node, at) { this.node = node; this.start = at; }, setEnd(_node, at) { this.end = at; },
        }),
        getSelection: () => ({removeAllRanges() {}, addRange(range) { selected = [range.node, range.start, range.end]; }}),
        // The page lets the paste be, and the browser's own command puts the text where the selection is.
        execCommand(_command, _show, value) {
            const [node, start, end] = selected;
            node.data = node.data.slice(0, start) + value + node.data.slice(end);
        },
    });
    const body = {
        localName: 'body', isContentEditable: true, parentElement: null, ownerDocument: inner, innerText: '',
        querySelectorAll: () => [], closest: () => null, dispatchEvent: () => true,
        focus() { document.activeElement = frame; inner.activeElement = body; },
    };
    Object.defineProperty(body, 'innerText', {get: () => text.data});
    inner.body = body;
    inner.querySelectorAll = selector => selector === '[contenteditable]' ? [body] : [];
    const frame = {localName: 'iframe', contentDocument: inner};
    const host = {localName: 'app-form', shadowRoot: made({'input, textarea': [field]})};
    const document = made({'*': [host, frame]}, {activeElement: null, getSelection: () => null});
    field.ownerDocument = document;
    const paste = runInNewContext(`(${script})`, {
        document, window: {document}, NodeFilter: {SHOW_TEXT: 4},
        DataTransfer: class {
            data = new Map();
            setData(type, value) { this.data.set(type, value); }
        },
        ClipboardEvent: class { constructor(_, options) { Object.assign(this, options); } },
        setTimeout: fn => fn(),
    });
    const greeted = await paste('paste', {find: 'Ann', text: 'Bo', pieces: ['Bo']});
    assert.equal(greeted.ok, true, greeted.error);
    assert.equal(field.value, 'Dear Bo, see you');
    const signed = await paste('paste', {find: 'Best wishes', text: 'Yours', pieces: ['Yours']});
    assert.equal(signed.ok, true, signed.error);
    assert.equal(text.data, 'Yours');
});

test('the focused field is measured where it is on the screen, for a private value typed into it to be painted over', () => {
    const document = {title: 'Pay', readyState: 'complete', body: {}, scrollingElement: {scrollWidth: 600, scrollHeight: 1200}};
    const window = {document};
    document.defaultView = window;
    const field = {
        ownerDocument: document,
        localName: 'input',
        type: 'text',
        readOnly: false,
        disabled: false,
        getAttribute: () => null,
        getBoundingClientRect: () => ({x: 30, y: 40, width: 200, height: 24}),
    };
    document.activeElement = field;
    const inspect = runInNewContext(`(${script})`, {
        document, window, innerWidth: 600, innerHeight: 300, scrollX: 0, scrollY: 500,
        location: {href: 'https://pay.shop.example/checkout'}, Node: {ELEMENT_NODE: 1},
    });
    const measured = inspect('measure');
    assert.deepEqual({...measured.focusBox}, {x: 30, y: 40, w: 200, h: 24});
    assert.equal(measured.editable, true);
    document.activeElement = null;
    assert.equal(inspect('measure').focusBox, null);
});

test('the box of a node is where it is on the screen, in view or not, and none for one that left the page', () => {
    const document = {};
    const window = {document};
    document.defaultView = window;
    const inner = {defaultView: {frameElement: {
        clientLeft: 2, clientTop: 3, ownerDocument: document, getBoundingClientRect: () => ({x: 100, y: 900}),
    }}};
    const at = (ownerDocument, x, y) => ({
        ownerDocument, nodeType: 1, isConnected: true, getBoundingClientRect: () => ({x, y, width: 50, height: 20}),
    });
    // A text has no box: a range over it does.
    const text = {nodeType: 3, isConnected: true, ownerDocument: document};
    document.createRange = () => ({
        selectNodeContents(node) { this.startContainer = node; },
        getBoundingClientRect: () => ({x: 7, y: 8, width: 90, height: 16}),
    });
    const nodes = [null, at(document, 10, 1400), at(inner, 10, 20), {...at(document, 0, 0), isConnected: false}, text];
    const inspect = runInNewContext(`(${script})`, {
        document, window, innerWidth: 600, innerHeight: 300, sidNodes: nodes, Node: {ELEMENT_NODE: 1},
    });
    assert.deepEqual({...inspect('box', 1)}, {x: 10, y: 1400, w: 50, h: 20});
    assert.deepEqual({...inspect('box', 2)}, {x: 112, y: 923, w: 50, h: 20});
    assert.equal(inspect('box', 3), null);
    assert.deepEqual({...inspect('box', 4)}, {x: 7, y: 8, w: 90, h: 16});
    assert.equal(inspect('box', 9), null);
});
