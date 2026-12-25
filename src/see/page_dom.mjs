// A page for the tests of the page script that is written as HTML: enough of a document for a script that goes through its elements, asks what
// is drawn of them and types into its fields. What a real browser makes of a page is not here.
//
// The text is well formed: every element is closed but `input`. `<template shadow>` is the shadow tree of the element around it, and what stands
// in an `<iframe>` is the document of the frame. Elements stand one below the other, 300 by 24, those of a parent with `row` side by side, and
// `at="x y w h"` puts one where it says. A part of the page is as large as what is in it.
import {runInNewContext} from 'node:vm';

import {script} from './page_script.mjs';

const ELEMENT = 1, TEXT = 3, COMMENT = 8;
const DRAWN = {display: 'block', visibility: 'visible', opacity: '1', position: 'static', overflowX: 'visible', overflowY: 'visible'};

class Text {
    constructor(textContent) {
        Object.assign(this, {nodeType: TEXT, textContent});
    }
}

/// The document of a page or a frame, or a shadow tree.
class Root {
    constructor(own) {
        Object.assign(this, {childNodes: [], activeElement: null, ...own});
    }
    getElementById(id) {
        return id ? every(this).find(el => el.id === id) || null : null;
    }
    querySelectorAll(asked) {
        return every(this).filter(el => asked === '*' || el.matches(asked));
    }
}

class Element {
    constructor(localName, attributes) {
        Object.assign(this, {nodeType: ELEMENT, localName, attributes, childNodes: [], parentElement: null, shadowRoot: null, isConnected: true, rect: null, on: {}, typed: attributes.value || ''});
        this.style = Object.fromEntries((attributes.style || '').split(';').filter(Boolean).map(one => one.split(':').map(part => part.trim())));
    }
    get id() { return this.attributes.id || ''; }
    get type() {
        const {type} = this.attributes;
        return this.localName === 'input' ? type || 'text' : this.localName === 'button' ? type || 'submit' : type;
    }
    get value() { return this.typed; }
    set value(value) { this.typed = String(value); }
    get maxLength() { return Number(this.attributes.maxlength ?? -1); }
    get readOnly() { return 'readonly' in this.attributes; }
    get disabled() { return 'disabled' in this.attributes; }
    get required() { return 'required' in this.attributes; }
    get inert() { return 'inert' in this.attributes; }
    get tabIndex() { return Number(this.attributes.tabindex ?? -1); }
    get baseURI() { return this.ownerDocument.defaultView.location.href; }
    get innerText() {
        return this.childNodes.map(node => node.nodeType === TEXT ? node.textContent : node.localName === 'script' || node.style?.display === 'none' ? '' : node.innerText).join(' ');
    }
    get textContent() { return this.innerText; }
    get previousSibling() {
        const beside = (this.parentElement || this.root).childNodes;
        return beside[beside.indexOf(this) - 1] || null;
    }
    get form() {
        const {form} = this.attributes;
        return form ? this.root.getElementById(form) : up(this).find(el => el.localName === 'form') || null;
    }
    get labels() {
        return every(this.root).filter(el => el.localName === 'label' && (el.attributes.for ? el.attributes.for === this.id : up(this).includes(el)));
    }
    get assignedSlot() {
        return this.parentElement?.shadowRoot ? every(this.parentElement.shadowRoot).find(el => el.localName === 'slot') || null : null;
    }
    assignedNodes() { return this.root.host?.childNodes || []; }
    getRootNode() { return this.root; }
    getAttribute(name) { return this.attributes[name] ?? null; }
    hasAttribute(name) { return name in this.attributes; }
    getBoundingClientRect() {
        if ([this, ...up(this)].some(el => el.style.display === 'none')) return rectOf(0, 0, 0, 0);
        return this.rect;
    }
    matches(asked) {
        return asked.split(',').some(one => {
            const [, name, rest] = one.trim().match(/^([\w-]*)(.*)$/);
            if (name && name !== this.localName) return false;
            return (rest.match(/\[[^\]]+\]|:[\w-]+/g) || []).every(part => {
                if (part === ':disabled') return this.disabled || up(this).some(el => el.localName === 'fieldset' && el.disabled);
                const [, key, value] = part.match(/^\[([\w-]+)(?:=["']?([^"'\]]*)["']?)?\]$/) || [];
                return !!key && key in this.attributes && (value === undefined || this.attributes[key] === value);
            });
        });
    }
    addEventListener() {}
    removeEventListener() {}
    dispatchEvent(event) {
        for (const el of [this, ...up(this)]) el.on[event.type]?.(this);
        return true;
    }
    focus() {
        for (let el = this; el; el = el.root.host || el.ownerDocument.defaultView.frameElement) el.root.activeElement = el;
        this.on.focus?.(this);
    }
    blur() {
        this.root.activeElement = null;
    }
    select() {}
}

const rectOf = (x, y, width, height) => ({x, y, width, height, right: x + width, bottom: y + height});
const up = el => el.parentElement ? [el.parentElement, ...up(el.parentElement)] : [];
const every = root => root.childNodes.filter(node => node.nodeType === ELEMENT).flatMap(el => [el, ...every(el)]);

/// Puts what `html` says into `root`.
function read(html, root, frame) {
    const open = [];
    for (const [, comment, closed, tag, attributes, text] of html.matchAll(/(<!--.*?-->)|<\/([\w-]+)>|<([\w-]+)((?:\s+[\w-]+(?:=(?:"[^"]*"|[^\s">]+))?)*)\s*>|([^<]+)/g)) {
        const parent = open.at(-1);
        const into = parent || root;
        if (comment) into.childNodes.push({nodeType: COMMENT, textContent: comment});
        else if (closed) open.pop();
        else if (text) text.trim() && into.childNodes.push(new Text(text));
        else {
            const own = Object.fromEntries(Array.from(attributes.matchAll(/([\w-]+)(?:=(?:"([^"]*)"|([^\s">]+)))?/g), ([, name, quoted, bare]) => [name, quoted ?? bare ?? '']));
            if (tag === 'template') {
                const shadow = parent.shadowRoot = new Root({host: parent, tree: true});
                open.push(shadow);
                continue;
            }
            const el = new Element(tag, own);
            into.childNodes.push(el);
            if (tag !== 'input') open.push(el);
        }
    }
    const own = (nodes, root, parentElement = null) => nodes.forEach(el => {
        Object.assign(el, {root, ownerDocument: frame, isConnected: true, parentElement});
        if (!(el instanceof Element)) return;
        if (el.shadowRoot) own(el.shadowRoot.childNodes, el.shadowRoot);
        own(el.childNodes, root, el);
    });
    own(root.childNodes, root);
}

/// Gives every element its place, from `x` and `y` on, and says where the next one stands.
function place(el, x, y, sideways = false) {
    const [left, top, width, height] = (el.attributes.at || '').split(' ').map(Number);
    if (el.attributes.at) el.rect = rectOf(left, top, width, height);
    const drawn = el.localName === 'slot' ? el.assignedNodes() : (el.shadowRoot || el).childNodes;
    const nodes = drawn.filter(node => node.nodeType === ELEMENT);
    let at = [x, y];
    for (const node of nodes) at = place(node, ...at, 'row' in el.attributes);
    const size = el.maxLength === 1 ? 30 : 300;
    if (!el.rect) {
        const rects = nodes.map(node => node.rect).filter(rect => rect.width);
        const [right, bottom] = [Math.max(...rects.map(rect => rect.right)), Math.max(...rects.map(rect => rect.bottom))];
        const [from, down] = [Math.min(...rects.map(rect => rect.x)), Math.min(...rects.map(rect => rect.y))];
        el.rect = rects.length ? rectOf(from, down, right - from, bottom - down) : rectOf(x, y, size, 24);
    }
    if (el.attributes.at || el.style.display === 'none') return [x, y];
    return sideways ? [el.rect.right + 6, y] : [x, el.rect.bottom + 6];
}

/// The page that `html` writes, with the page script on it. `run` gives what an operation answers as the harness gets it, `get` finds an element
/// by its id wherever it is, and `type` types into what has the keyboard, as the browser does.
export function page(html, {href = 'https://site.example/enter', over = () => null} = {}) {
    const found = [];
    const make = (html, href, frameElement) => {
        const document = new Root({nodeType: 9, title: 'Enter', readyState: 'complete', scrollingElement: null});
        const window = {document, frameElement, location: {href}, innerWidth: 800, innerHeight: 600, scrollX: 0, scrollY: 0};
        window.Event = class { constructor(type, init) { Object.assign(this, init, {type}); } };
        window.getComputedStyle = el => {
            const {overflow = 'visible'} = el.style;
            return {...DRAWN, overflowX: overflow, overflowY: overflow, ...el.style};
        };
        document.defaultView = window;
        document.createRange = () => ({selectNodeContents(node) { this.startContainer = node; }, getBoundingClientRect() { return this.startContainer.parentElement.getBoundingClientRect(); }});
        // What lies over a point: what the test says, else the innermost element there, as the document of the page knows it.
        document.elementFromPoint = (x, y) => {
            const hit = every(document).filter(el => el.rect && x >= el.rect.x && x < el.rect.right && y >= el.rect.y && y < el.rect.bottom && el.style.display !== 'none').at(-1) || null;
            return over(x, y, document) || hit;
        };
        read(`<body>${html}</body>`, document, document);
        [document.body] = document.childNodes;
        place(document.body, 10, 10);
        const all = root => every(root).flatMap(el => [el, ...el.shadowRoot ? all(el.shadowRoot) : []]);
        for (const el of all(document)) {
            found.push(el);
            if (el.localName !== 'iframe') continue;
            const inner = (el.childNodes[0]?.textContent || '').replaceAll('{', '<').replaceAll('}', '>');
            el.childNodes = [];
            if (!('other' in el.attributes)) el.contentDocument = make(inner, el.attributes.src || 'about:srcdoc', el);
        }
        return document;
    };
    const document = make(html, href, null);
    const window = document.defaultView;
    const context = {document, window, location: window.location, innerWidth: 800, innerHeight: 600, scrollX: 0, scrollY: 0, performance, URL, setTimeout, clearTimeout,
        Node: {TEXT_NODE: TEXT, ELEMENT_NODE: ELEMENT, COMMENT_NODE: COMMENT}, MutationObserver: class { observe() {} disconnect() {} }};
    const run = runInNewContext(`(${script})`, context);
    const active = () => {
        let el = document.activeElement;
        for (let inner; (inner = el?.shadowRoot?.activeElement || el?.contentDocument?.activeElement);) el = inner;
        return el;
    };
    return {
        document, active, all: found,
        get: id => found.find(el => el.id === id && el.isConnected),
        run: (operation, args = null) => JSON.parse(JSON.stringify(run(operation, args) ?? null)),
        type(words) {
            const el = active();
            el.value = (el.value + words).slice(0, el.maxLength < 0 ? undefined : el.maxLength);
            el.dispatchEvent({type: 'input'});
        },
    };
}
