import assert from 'node:assert/strict';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

import {script} from './page_script.mjs';

/// A page that holds one iframe, of another site's (`sealed`, its document out of the script's reach) or of its own.
function page(sealed) {
    const document = {title: 'Create', readyState: 'complete', body: {}, scrollingElement: {scrollWidth: 1200, scrollHeight: 1800},
        hasFocus: () => true};
    const window = {document};
    document.defaultView = window;
    const frame = {
        ownerDocument: document,
        isConnected: true,
        localName: 'iframe',
        contentDocument: sealed ? null : {activeElement: null},
        clientLeft: 2, clientTop: 3, clientWidth: 496, clientHeight: 394,
        getBoundingClientRect: () => ({x: 100, y: 200, width: 500, height: 400}),
    };
    document.activeElement = frame;
    const inspect = runInNewContext(`(${script})`, {
        document, window, innerWidth: 1200, innerHeight: 800, scrollX: 0, scrollY: 0,
        location: {href: 'https://account.example/create'}, Node: {ELEMENT_NODE: 1}, sidNodes: [null, frame],
    });
    return inspect;
}

test('a page that gave the keyboard to another site\'s frame says so, for the frame\'s own script to say what has it', () => {
    const measured = page(true)('measure');
    assert.equal(measured.sealedFocus, true);
    assert.equal(measured.hasFocus, true);
    assert.equal(page(false)('measure').sealedFocus, false);
});

test('the box of another site\'s frame is its document\'s, in the viewport\'s pixels; a frame of the page\'s own has none', () => {
    assert.deepEqual({...page(true)('frame_box', 1)}, {x: 102, y: 203, w: 496, h: 394, vw: 1200, vh: 800});
    assert.equal(page(false)('frame_box', 1), null);
    assert.equal(page(true)('frame_box', 7), null);
});
