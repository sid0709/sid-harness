// What no model reads of a page (`page_private.js`): its password boxes, also when the page shows their letters, and the fields a private
// detail of the person's was typed into.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

import {script} from './page_script.mjs';

/// An element of a page small enough for these tests: its attributes, its children, and whether it shows.
class Element {
    constructor(localName, {attributes = {}, children = [], ...own} = {}) {
        Object.assign(this, {
            localName, attributes, nodeType: 1, childNodes: children, isConnected: true, shows: true, style: {}, labels: [], tabIndex: -1,
            value: '', innerText: '', readOnly: false, disabled: false, form: null, root: null, ...own,
        });
    }
    get type() {
        return this.localName === 'input' ? this.attributes.type || 'text' : undefined;
    }
    set type(type) {
        this.attributes.type = type;
    }
    get id() {
        return this.attributes.id || '';
    }
    getAttribute(name) {
        return this.attributes[name] ?? null;
    }
    hasAttribute(name) {
        return name in this.attributes;
    }
    getRootNode() {
        return this.root;
    }
    getBoundingClientRect() {
        return this.shows ? {x: 10, y: 20, width: 200, height: 24, right: 210} : {x: 0, y: 0, width: 0, height: 0, right: 0};
    }
    matches() {
        return false;
    }
    dispatchEvent() {
        return true;
    }
}

/// A page of these elements with the page script on it. `put` takes one off the page and puts others in its place.
function page(...elements) {
    const document = {title: 'Enter', readyState: 'complete', activeElement: null, scrollingElement: null};
    const all = (nodes = document.body.childNodes) => nodes.flatMap(el => [el, ...all(el.childNodes)]);
    const find = asked => asked === '*' ? all() : all().filter(el => el.localName === 'input' && el.type === 'password');
    document.body = new Element('body', {children: elements});
    document.querySelectorAll = find;
    const window = {document, Event: class {}};
    window.getComputedStyle = el => ({visibility: 'visible', display: el.shows ? 'block' : 'none', opacity: '1', overflowY: 'visible', ...el.style});
    document.defaultView = window;
    const own = el => Object.assign(el, {ownerDocument: document, root: document});
    [document.body, ...all()].forEach(own);
    const run = runInNewContext(`(${script})`, {
        document, window, innerWidth: 600, innerHeight: 300, scrollX: 0, scrollY: 0, performance, location: {href: 'https://site.example/enter'},
        Node: {TEXT_NODE: 3, ELEMENT_NODE: 1, COMMENT_NODE: 8}, MutationObserver: class { observe() {} disconnect() {} },
    });
    return {
        document,
        run,
        look: () => Array.from(run('snapshot').page.nodes).filter(node => node.role === 'textbox').map(({name, value, kind, secret, veiled}) => ({name, value, kind, secret: !!secret, veiled: !!veiled})),
        put(old, ...next) {
            Object.assign(old, {isConnected: false, shows: false});
            next.forEach(own);
            document.body.childNodes.splice(document.body.childNodes.indexOf(old), 1, ...next);
        },
    };
}

const input = (type, attributes = {}, own = {}) => new Element('input', {attributes: {type, ...attributes}, ...own});

test('a password box is one still when the page shows its letters', () => {
    const box = input('password', {name: 'word', 'aria-label': 'Password'});
    const {look} = page(box);
    assert.deepEqual(look(), [{name: 'Password', value: '', kind: 'password', secret: true, veiled: false}]);
    box.value = 'quiet harbour';
    assert.equal(look()[0].veiled, false, 'its dots can be seen by anyone');
    box.type = 'text';
    assert.deepEqual(look(), [{name: 'Password', value: '', kind: 'password', secret: true, veiled: true}]);
    // The button in its label says something else now.
    for (const [before, after] of [['Password Show', 'Password Hide'], ['Show password', 'Hide password'], ['パスワードを表示', 'パスワードを隠す'], ['Passwort anzeigen', 'Passwort verbergen']]) {
        const box = input('password', {'aria-label': before}, {value: 'quiet harbour'});
        const {look} = page(box);
        look();
        box.type = 'text';
        box.attributes['aria-label'] = after;
        assert.equal(look()[0].veiled, true, after);
    }
});

test('a box the page makes another field of is an ordinary one again', () => {
    for (const [before, after] of [[{name: 'word'}, {name: 'city'}], [{id: 'word'}, {id: 'city'}], [{}, {}]]) {
        const box = input('password', {...before, 'aria-label': 'Password'}, {value: 'quiet harbour'});
        const {look} = page(box);
        look();
        box.attributes = {type: 'text', ...after, 'aria-label': 'City'};
        box.value = 'Busan';
        assert.deepEqual(look(), [{name: 'City', value: 'Busan', kind: 'text', secret: false, veiled: false}]);
    }
});

test('a box with the letters of a password box that is out of sight is one', () => {
    // A page with a second box for the letters, which stands beside the first.
    const box = input('password', {id: 'word', 'aria-label': 'Password'}, {value: 'quiet harbour'});
    const letters = input('text', {id: 'word-letters', 'aria-label': 'What you type'}, {shows: false});
    const {look} = page(input('text', {name: 'user', 'aria-label': 'User name'}, {value: 'kim'}), box, letters);
    look();
    letters.value = box.value;
    Object.assign(letters, {shows: true});
    box.shows = false;
    assert.deepEqual(look().map(node => [node.name, node.value, node.veiled]), [['User name', 'kim', false], ['What you type', '', true]]);
    letters.value += '!';
    assert.equal(look()[1].veiled, true, 'what is typed on there is the same word');
    // A page that draws the box anew.
    for (const [value, label] of [['quiet harbour', 'Your word'], ['quiet harbour!', 'Password']]) {
        const box = input('password', {name: 'word', 'aria-label': 'Password'}, {value: 'quiet harbour'});
        const {look, put} = page(box);
        look();
        put(box, input('text', {name: 'word', 'aria-label': label}, {value}));
        assert.deepEqual(look().map(node => [node.value, node.kind, node.veiled]), [['', 'password', true]], label);
    }
    // One that goes for another step of the form leaves nothing behind it.
    const last = input('password', {name: 'word', 'aria-label': 'Password'}, {value: 'quiet harbour'});
    const next = page(last);
    next.look();
    next.put(last, input('text', {name: 'city', 'aria-label': 'City'}, {value: 'Busan'}), input('text', {name: 'street', 'aria-label': 'Street'}));
    assert.deepEqual(next.look().map(node => [node.value, node.kind, node.veiled]), [['Busan', 'text', false], ['', 'text', false]]);
});

test('the marks a page itself gives a field are read, and one that only keeps the browser from filling it in is none', () => {
    const {look} = page(
        input('text', {autocomplete: 'section-a current-password', 'aria-label': 'Word'}, {value: 'one'}),
        input('text', {'aria-label': 'Pin'}, {value: 'two', style: {webkitTextSecurity: 'disc'}}),
        input('tel', {autocomplete: 'one-time-code', 'aria-label': 'Code'}, {value: '482913'}),
        input('text', {autocomplete: 'new-password', 'aria-label': 'City'}, {value: 'Busan'}),
    );
    assert.deepEqual(look(), [
        {name: 'Word', value: '', kind: 'password', secret: true, veiled: true},
        {name: 'Pin', value: '', kind: 'password', secret: true, veiled: false},
        {name: 'Code', value: '482913', kind: 'tel', secret: true, veiled: false},
        {name: 'City', value: 'Busan', kind: 'text', secret: false, veiled: false},
    ]);
});

test('a box is kept in mind with no look at the page', () => {
    const box = input('password', {name: 'word', 'aria-label': 'Password'}, {value: 'quiet harbour'});
    const {look, run} = page(new Element('div', {children: [box]}));
    assert.equal(run('mind_passwords'), true);
    box.type = 'text';
    assert.deepEqual(look().map(node => [node.value, node.veiled]), [['', true]]);
});

test('a field a private detail was typed into is one until it holds words of the run\'s own, or was emptied', () => {
    const field = input('text', {name: 'flat', 'aria-label': 'Flat'});
    const {document, run} = page(field);
    // Undefined: nothing is said of it.
    const veiled = () => run('snapshot').page.nodes.find(node => node.role === 'textbox').veiled;
    assert.equal(run('private', null), null, 'no field has the keyboard');
    document.activeElement = field;
    assert.equal(run('private', null), true);
    assert.equal(veiled(), undefined, 'it holds nothing yet');
    field.value = '7b';
    assert.equal(veiled(), true);
    assert.equal(run('snapshot').focus.veiled, true);
    // The run types there again, words of its own: it is told before they are there.
    assert.equal(run('private', {words: '+1 555 0100'}), true);
    assert.equal(veiled(), true, 'the old words stand there still');
    field.value = '(1) 555-0100';
    assert.equal(veiled(), false, 'the page writes them its own way');
    assert.equal(run('snapshot').focus.veiled, undefined);
    field.value = '(1) 555-0100 7b';
    assert.equal(veiled(), true, 'something else came to them');
    // A page that asks its next question in the same field.
    run('private', null);
    field.value = '7c';
    assert.equal(veiled(), true);
    field.value = '';
    assert.equal(veiled(), false);
    field.value = 'Busan';
    assert.equal(veiled(), false);
});

test('a form filled in again and a paste are words of the run\'s own too', async () => {
    const field = input('text', {name: 'flat', 'aria-label': 'Flat'});
    const {document, look, run} = page(field);
    document.activeElement = field;
    run('private', null);
    field.value = '7b';
    assert.equal(look()[0].veiled, true);
    const handle = run('eval_find', {gen: 1, by: 'label', text: 'Flat'}).matches[0].handle;
    run('eval_set', {gen: 1, handle, text: 'none'});
    assert.equal(field.value, 'none');
    assert.equal(look()[0].veiled, false);
});

test('a script is told no more of such a field than a look', () => {
    const word = input('password', {name: 'word', 'aria-label': 'Password'}, {value: 'quiet harbour'});
    const flat = input('text', {name: 'flat', 'aria-label': 'Flat'}, {value: '7b'});
    const {document, look, run} = page(word, flat);
    look();
    word.type = 'text';
    document.activeElement = flat;
    run('private', null);
    const found = by => run('eval_find', {gen: 1, by: 'role', role: 'textbox', name: by}).matches[0];
    const read = by => {
        const {handle, type, value} = found(by);
        return [type, value, run('eval_state', {gen: 1, handle}).value];
    };
    assert.deepEqual(read('Password'), ['password', '[hidden]', '']);
    assert.deepEqual(read('Flat'), ['text', '[private]', '[private]']);
    assert.equal(run('eval_state', {gen: 1, handle: found('Flat').handle}).length, 2);
});
