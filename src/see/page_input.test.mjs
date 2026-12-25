import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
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
    getRootNode() {
        return {};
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

test('the offline fixture changes the checked state seen in the page map', () => {
    const html = readFileSync(new URL('../../tests/pages/verification.html', import.meta.url), 'utf8');
    const label = html.match(/<input type="checkbox" aria-label="([^"]+)"/)[1];
    const exercise = element('button');
    const {document, run} = page(exercise);
    const box = element('input', {
        ownerDocument: document, nodeType: 1, childNodes: [], type: 'checkbox', checked: false,
        getRootNode: () => document,
        getAttribute: key => key === 'aria-label' ? label : null,
        matches: () => false,
        getBoundingClientRect: () => ({x: 10, y: 10, width: 20, height: 20}),
        addEventListener(name, fn) { assert.equal(name, 'change'); this.change = fn; },
        click() { this.checked = !this.checked; this.change(); },
    });
    exercise.ownerDocument = document;
    exercise.focus = () => {};
    exercise.addEventListener = (name, fn) => {
        assert.equal(name, 'click');
        exercise.dispatchEvent = event => {
            if (event.type === name) fn();
            return true;
        };
    };
    const status = {};
    document.getElementById = id => ({fixture: box, exercise, status})[id];
    document.body = box;
    document.readyState = 'complete';
    const window = document.defaultView;
    window.getComputedStyle = () => ({visibility: 'visible'});
    const context = {
        window, document, innerWidth: 600, innerHeight: 300, scrollX: 0, scrollY: 0,
        Node: {TEXT_NODE: 3, ELEMENT_NODE: 1}, MutationObserver: class { observe() {} }, performance,
        location: {href: 'https://local.example/verification.html', hash: ''},
        addEventListener() {},
    };
    runInNewContext(html.match(/<script>([\s\S]+?)<\/script>/)[1], context);
    const inspect = runInNewContext('(' + script + ')', context);
    const read = () => inspect('snapshot').page.nodes[0];
    assert.equal(read().role, 'checkbox');
    assert.equal(read().name, 'I am human');
    assert.equal(read().states.includes('checked'), false);
    // The test button triggers the fixture's own event handler.
    const at = {type: 'mouse', x: 40, y: 20, button: 'left', clicks: 1, modifiers: 0};
    run({...at, event: 'pressed', held: 1});
    run({...at, event: 'released', held: 0});
    assert.equal(status.textContent, 'Local checkbox checked.');
    assert.equal(read().states.includes('checked'), true);
});

test('a dropdown a click lands on takes the keyboard with no event, so no list opens; one with the keyboard says so', () => {
    const select = element('select', {multiple: false, size: 0, disabled: false, isConnected: true, nodeType: 1});
    const {document, run} = page(select);
    select.ownerDocument = document;
    select.focus = () => { document.activeElement = select; };
    assert.equal(run({type: 'dropdown', x: 40, y: 20}).dropdown, true);
    assert.equal(document.activeElement, select, 'the dropdown has the keyboard');
    assert.deepEqual(select.seen, [], 'no press, so no list');
    assert.equal(run({type: 'dropdown'}).dropdown, true, 'the control with the keyboard is a dropdown');
    const listBox = element('select', {multiple: true, isConnected: true, nodeType: 1});
    assert.equal(page(listBox).run({type: 'dropdown', x: 1, y: 1}).dropdown, false, 'a list box opens no menu');
    const button = element('button', {isConnected: true, nodeType: 1, closest: () => null});
    assert.equal(page(button).run({type: 'dropdown', x: 1, y: 1}).dropdown, false);
    assert.equal(page(button, button).run({type: 'dropdown'}).dropdown, false);
});

test('repairing lost focus requires the same visible named input and never inserts text', () => {
    let hit, calls = 0;
    const document = {activeElement: null, elementFromPoint: () => hit, readyState: 'complete'};
    const window = {document};
    document.defaultView = window;
    const field = {
        ownerDocument: document, localName: 'input', type: 'text', isConnected: true, value: 'unchanged',
        getAttribute: key => key === 'aria-label' ? 'City' : null,
        getRootNode: () => document, matches: () => false,
        getBoundingClientRect: () => ({x: 10, y: 15, width: 30, height: 20}),
        focus() { calls++; document.activeElement = this; },
    };
    const run = runInNewContext(`(${script})`, {
        document, window, sidNodes: [null, field], location: {href: 'https://example.test/'},
        innerWidth: 800, innerHeight: 600, scrollX: 0, scrollY: 0,
    });
    const request = {type: 'refocus', id: 1, name: 'City', role: 'textbox', x: 20, y: 20};
    hit = {};
    assert.equal(run('input', request), false);
    hit = field;
    assert.equal(run('input', {...request, name: 'Other'}), false);
    field.disabled = true;
    assert.equal(run('input', request), false);
    field.disabled = false;
    document.activeElement = {localName: 'input'};
    assert.equal(run('input', request), false);
    document.activeElement = null;
    assert.equal(run('input', request), true);
    assert.equal(run('measure').focusId, 1);
    assert.equal(calls, 1);
    assert.equal(field.value, 'unchanged');
});

test('direct field focus moves to an empty named box only and checks focus after page handlers', () => {
    const first = {localName: 'input', value: 'River'};
    const document = {activeElement: first};
    const window = {document};
    const field = {
        ownerDocument: document, localName: 'input', type: 'text', isConnected: true, value: '',
        getAttribute: key => key === 'aria-label' ? 'Destination' : null,
        getRootNode: () => document, matches: () => false,
        focus() { document.activeElement = this; },
    };
    const run = runInNewContext(`(${script})`, {document, window, sidNodes: [null, first, field]});
    const request = {type: 'focusField', id: 2, name: 'Destination', role: 'textbox', x: 15, y: 20};
    document.elementFromPoint = () => first;
    assert.equal(run('input', request), false);
    document.elementFromPoint = () => field;
    field.value = 'already present';
    assert.equal(run('input', request), false);
    field.value = '';
    assert.equal(run('input', request), true);
    assert.equal(first.value, 'River');
    assert.equal(document.activeElement, field);
    field.focus = () => { document.activeElement = first; };
    assert.equal(run('input', request), false);
});

test('a visible option label wins over a different option’s internal value', () => {
    const options = ['3','4'].map((label, index) => ({index, label, value: String(index+4), matches: () => false}));
    const select = element('select', {options});
    const run = runInNewContext(`(${script})`, {document: {activeElement: select}, ...events});
    assert.equal(run('choose', '4'), '4');
    assert.equal(select.selectedIndex, 1);
    assert.deepEqual(select.seen, ['input', 'change']);
});

test('text typed again replaces only what the run typed into that field before', () => {
    const field = new Field();
    field.select = () => field.setSelectionRange(0, field.value.length);
    const document = {activeElement: field};
    const window = {document, ...events};
    document.defaultView = window;
    const run = runInNewContext(`(${script})`, {document, window, sidNodes: [null, field], ...events});
    const retype = (extra = {}) => run('input', {type: 'retype', id: 1, select: true, scripted: true, ...extra});
    const type = text => run('input', {type: 'text', text});

    field.value = '+1 ';
    field.setSelectionRange(3, 3);
    assert.equal(retype(), false, 'the page put this there');
    type('555 0100');
    assert.equal(field.value, '+1 555 0100');
    assert.equal(retype({select: false}), false, 'the plan placed the caret');
    type(' x2');
    assert.equal(field.value, '+1 555 0100 x2');
    assert.equal(retype({id: 0}), false, 'another field is meant');
    assert.equal(retype(), true);
    type('555 0199');
    assert.equal(field.value, '555 0199');
    field.value = '';
    assert.equal(retype(), false, 'nothing is left there to replace');
    field.value = 'again';
    field.localName = 'textarea';
    assert.equal(retype(), false, 'a text area is added to');
    field.localName = 'input';
    field.type = 'password';
    assert.equal(retype(), true, 'nobody can see that a password was added to');
    field.readOnly = true;
    assert.equal(retype(), false);
});

test('an email field, which tells no selection, is emptied for text typed again by script', () => {
    const field = new Field();
    Object.assign(field, {type: 'email', select: () => {}, setSelectionRange: () => { throw new Error('no selection'); }, selectionStart: null, selectionEnd: null});
    const document = {activeElement: field};
    const window = {document, ...events};
    document.defaultView = window;
    const run = runInNewContext(`(${script})`, {document, window, sidNodes: [null, field], ...events});
    for (const address of ['ada@old.example', 'ada@new.example']) {
        run('input', {type: 'retype', id: 1, select: true, scripted: true});
        run('input', {type: 'text', text: address});
        assert.equal(field.value, address);
    }
    assert.equal(run('input', {type: 'retype', id: 1, select: true, scripted: false}), true);
    assert.equal(field.value, 'ada@new.example', 'real input replaces the selection itself');
});
