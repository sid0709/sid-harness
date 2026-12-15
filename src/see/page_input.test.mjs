import assert from 'node:assert/strict';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

import {script} from './page_script.mjs';

// The events a page's window makes, as plain objects that keep what they were made with.
const events = {};
for (const kind of ['Event', 'MouseEvent', 'PointerEvent', 'InputEvent', 'KeyboardEvent', 'WheelEvent']) {
    events[kind] = class {
        constructor(type, init = {}) {
            Object.assign(this, init, {type, kind});
        }
        preventDefault() {
            this.cancelled = true;
        }
    };
}

/// A page whose `elementFromPoint` gives `at`, and the page script to run on it.
function page(at, focused = null) {
    const document = {
        activeElement: focused,
        elementFromPoint: () => at,
        querySelectorAll: () => [],
        createTextNode: text => ({text}),
    };
    const window = {document, ...events};
    document.defaultView = window;
    const run = runInNewContext(`(${script})`, {document, window, ...events});
    return {document, run: args => run('input', args)};
}

function element(localName, extra = {}) {
    const el = {
        localName,
        seen: [],
        getAttribute: () => null,
        hasAttribute: () => false,
        dispatchEvent(event) {
            el.seen.push(event.type);
            return !event.cancelled;
        },
        contains: other => other === el,
        closest: () => el,
        ...extra,
    };
    return el;
}

/// A text field with its value on its prototype, as the browser's fields have it: the script sets it through that.
class Field {
    constructor() {
        this.localName = 'input';
        this.type = 'text';
        this.seen = [];
        this.stored = '';
        this.selectionStart = 0;
        this.selectionEnd = 0;
    }
    get value() {
        return this.stored;
    }
    set value(next) {
        this.stored = next;
    }
    setSelectionRange(start, end) {
        this.selectionStart = start;
        this.selectionEnd = end;
    }
    getAttribute() {
        return null;
    }
    dispatchEvent(event) {
        this.seen.push(event.type);
        return true;
    }
}

test('a click at a point presses, focuses and clicks what is there, as a person would', () => {
    const button = element('button');
    const {document, run} = page(button);
    button.ownerDocument = document;
    button.focus = () => { document.activeElement = button; };
    const at = {x: 40, y: 20, button: 'left', held: 1, clicks: 1, modifiers: 0};
    assert.equal(run({type: 'mouse', event: 'moved', ...at, held: 0, clicks: 0}), true);
    assert.equal(run({type: 'mouse', event: 'pressed', ...at}), true);
    assert.equal(document.activeElement, button, 'the press moves the focus');
    assert.equal(run({type: 'mouse', event: 'released', ...at, held: 0}), true);
    assert.deepEqual(button.seen, [
        'pointerover', 'mouseover', 'pointermove', 'mousemove', 'pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click',
    ]);
});

test('text goes into the focused field through its own setter, and the page is told', () => {
    const field = new Field();
    const {run} = page(null, field);
    assert.equal(run({type: 'text', text: 'Ada'}), true);
    assert.equal(field.value, 'Ada');
    assert.equal(field.selectionStart, 3);
    assert.deepEqual(field.seen, ['beforeinput', 'input', 'change']);
    assert.equal(run({type: 'key', chord: 'Backspace'}), true);
    assert.equal(field.value, 'Ad');
});

test('Enter in a field of a form sends the form', () => {
    let sent = 0;
    const field = new Field();
    field.form = {requestSubmit: () => { sent += 1; }};
    const {run} = page(null, field);
    assert.equal(run({type: 'key', chord: 'Enter'}), true);
    assert.equal(sent, 1);
    assert.deepEqual(field.seen, ['keydown', 'keyup']);
});

test('a drag and a file picker are a person\'s to do', () => {
    const file = element('input', {type: 'file'});
    const {run} = page(file);
    const at = {x: 5, y: 5, button: 'left', clicks: 1, modifiers: 0};
    run({type: 'mouse', event: 'pressed', ...at, held: 1});
    assert.match(run({type: 'mouse', event: 'moved', ...at, held: 1}).error, /drag/);
    assert.equal(run({type: 'mouse', event: 'released', ...at, held: 0}), true);
    assert.ok(!file.seen.includes('click'), 'a drag let go is no click');
    run({type: 'mouse', event: 'pressed', ...at, held: 1});
    assert.match(run({type: 'mouse', event: 'released', ...at, held: 0}).error, /file picker/);
    assert.ok(!file.seen.includes('click'), 'no click reaches the file control');
});
