// The forms of a page (`page_forms.js`) in all the ways that pages make them. The pages are nobody's.
import assert from 'node:assert/strict';
import {test} from 'node:test';

import {page} from './page_dom.mjs';

const forms = html => (typeof html === 'string' ? page(html) : html).run('forms');
/// A form in short: its fields by what they are for and by name, and its button's name.
const brief = ({fields, button}) => [...fields.map(({kind, name}) => `${kind}: ${name}`), button ? `[${button.name}]` : 'no button'];
const only = html => {
    const found = forms(html);
    assert.equal(found.length, 1, JSON.stringify(found.map(brief)));
    return found[0];
};

test('what a form asks for is told by its marks, whatever it is', () => {
    const asks = {
        'a user name and a password': ['<label>User name<input name=user></label><label>Password<input type=password></label><button>Sign in</button>',
            ['username: User name', 'password: Password', '[Sign in]']],
        'a number and a date': ['<label>Licence number<input required></label><label>Date of birth<input placeholder="DD.MM.YYYY"></label><button>Continue</button>',
            ['other: Licence number', 'other: Date of birth', '[Continue]']],
        'an API key': ['<label>API key<input type=password autocomplete=off></label><button>Connect</button>', ['password: API key', '[Connect]']],
        'an account number': ['<label>Account number<input inputmode=numeric></label><button>Add</button>', ['other: Account number', '[Add]']],
        'a card': ['<label>Name on the card<input autocomplete="cc-name"></label><label>Number<input autocomplete="section-pay cc-number"></label>'
            + '<label>Good until<input autocomplete="cc-exp"></label><label>Code<input type=password autocomplete="cc-csc"></label><button>Pay</button>',
            ['card: Name on the card', 'card: Number', 'card: Good until', 'card: Code', '[Pay]']],
        'a code': ['<label>Code<input inputmode=numeric autocomplete="one-time-code"></label><button>Check</button>', ['code: Code', '[Check]']],
        'a new password': ['<label>Now<input type=password autocomplete="current-password"></label><label>New<input type=password autocomplete="new-password"></label>'
            + '<label>Again<input type=password autocomplete="new-password"></label><button>Change</button>',
            ['password: Now', 'newPassword: New', 'newPassword: Again', '[Change]']],
    };
    for (const [asked, [html, told]] of Object.entries(asks)) assert.deepEqual(brief(only(`<form>${html}</form>`)), told, asked);
});

test('the words of a page have no part in it', () => {
    const words = [['ユーザー名', 'パスワード', 'ログイン'], ['Benutzername', 'Passwort', 'Anmelden'], ['اسم المستخدم', 'كلمة المرور', 'تسجيل الدخول'], ['x', 'y', 'z'], ['Password', 'User name', 'Cancel']];
    for (const [user, word, send] of words) {
        const form = only(`<form dir=auto><label for=a>${user}</label><input id=a><label for=b>${word}</label><input id=b type=password><button>${send}</button></form>`);
        assert.deepEqual(brief(form), [`username: ${user}`, `password: ${word}`, `[${send}]`]);
        assert.deepEqual(form.fields.map(field => field.masked), [false, true]);
    }
    // One that turns the direction of the words after it, or goes over several lines, is one line of plain text.
    assert.equal(only('<form><label>Pass\u202e\u0007\n  word<input type=password></label></form>').fields[0].name, 'Pass word');
});

test('a user name is the text box right before a password box, and the one a page names so', () => {
    const kinds = html => only(`<form>${html}</form>`).fields.map(field => field.kind);
    assert.deepEqual(kinds('<input name=full><input type=email><input type=password><input type=password>'), ['other', 'username', 'password', 'password']);
    assert.deepEqual(kinds('<input autocomplete="username webauthn"><input name=shop><input type=password>'), ['username', 'other', 'password']);
    assert.deepEqual(kinds('<input type=email autocomplete=username>'), ['username']);
    assert.deepEqual(kinds('<input type=email autocomplete=email>'), ['other']);
    assert.deepEqual(kinds('<input autocomplete="cc-number"><input name=until><input type=password>'), ['card', 'other', 'password']);
    assert.deepEqual(kinds('<textarea></textarea><input type=password>'), ['other', 'password']);
    // Pages give this name to a field that the browser is to leave alone.
    assert.deepEqual(kinds('<input name=city autocomplete="new-password"><input name=street>'), ['other', 'other']);
    // A box whose letters show, by its mark.
    const [shown] = only('<form><input autocomplete="current-password"></form>').fields;
    assert.deepEqual([shown.kind, shown.masked], ['password', false]);
});

test('which part of a card a field takes is told by its mark', () => {
    const parts = html => only(`<form>${html}</form>`).fields.map(({kind, card}) => [kind, card]);
    const marked = (mark, more = '') => `<input autocomplete="${mark}" ${more}>`;
    assert.deepEqual(parts(marked('cc-name') + marked('section-pay billing CC-number') + marked('cc-exp') + marked('cc-csc', 'type=password')),
        [['card', 'holder'], ['card', 'number'], ['card', 'expiry'], ['card', 'code']]);
    assert.deepEqual(parts(marked('cc-exp-month', 'maxlength=2') + marked('cc-exp-year', 'maxlength=4')), [['card', 'month'], ['card', 'year']]);
    assert.deepEqual(parts(marked('cc-exp-month') + marked('cc-exp-year', 'maxlength=2')), [['card', 'month'], ['card', 'shortYear']], 'it has room for two digits');
    assert.deepEqual(parts(`<div row>${marked('cc-csc', 'maxlength=1').repeat(3)}</div>`), [['card', 'code']], 'a row of boxes is one field');
    // None of these takes the whole of a part: half of the name, and four digits of the number.
    assert.deepEqual(parts(marked('cc-given-name') + marked('cc-number', 'maxlength=4').repeat(4) + marked('cc-exp')), [...Array(5).fill(['card', null]), ['card', 'expiry']]);
    // The words of a page say nothing of it.
    assert.deepEqual(parts('<label>Card number<input></label><label>Password<input type=password></label>'), [['username', null], ['password', null]]);
});

test('a field that cannot be seen or typed in is none', () => {
    const hidden = [
        '<input type=password style="display:none">', '<div style="display:none"><input type=password></div>', '<input type=password style="visibility:hidden">',
        '<div style="opacity:0"><input type=password></div>', '<input type=password at="-9000 10 300 24">', '<input type=password at="10 10 1 1">',
        '<div aria-hidden=true><input type=password></div>', '<div inert><input type=password></div>', '<input type=password readonly>', '<input type=password disabled>',
        '<fieldset disabled><input type=password></fieldset>', '<input type=password aria-disabled=true>', '<input type=hidden>', '<input type=checkbox>', '<input type=date>', '<input type=file>',
        // A step that waits beside the one on the screen, and one that is folded up.
        '<div at="10 10 300 200" style="overflow:hidden"><input type=password at="400 20 300 24"></div>',
        '<div at="10 60 300 0" style="overflow:hidden"><input type=password at="10 60 300 24"></div>',
    ];
    for (const html of hidden) assert.deepEqual(brief(only(`<form><label>Mail<input type=email></label>${html}<button>Next</button></form>`)), ['other: Mail', '[Next]'], html);
    const seen = [
        // One below the fold of a part that scrolls, in a part that hides what does not fit; one in a window of the page over a body that does not scroll.
        '<div at="10 10 300 100" style="overflow:hidden"><div at="10 10 300 100" style="overflow:auto"><input type=password at="10 400 300 24"></div></div>',
        '<div at="0 0 800 0" style="overflow:hidden"><div style="position:fixed"><input type=password at="10 90 300 24"></div></div>',
        '<div at="0 0 800 0" style="overflow:hidden"><div style="position:absolute"><input type=password at="10 90 300 24"></div></div>',
        '<input type=password at="10 4000 300 24">',
    ];
    for (const html of seen) assert.deepEqual(only(`<form>${html}<button>Next</button></form>`).fields.map(field => field.kind), ['password'], html);
});

test('how much a field holds is told, and never what', () => {
    const html = '<form><label>User name<input value="kim.minji"></label><label>Password<input type=password value="quiet harbour" required></label><button>Go</button></form>';
    const form = only(html);
    assert.deepEqual(form.fields.map(({holds, required}) => [holds, required]), [[9, false], [13, true]]);
    const told = JSON.stringify([form, page(html).run('form_field', {id: form.fields[1].id, act: 'length'})]);
    assert.ok(!told.includes('kim') && !told.includes('quiet'), told);
    // Nor as the name of one without a label, or of a box whose text stands in its label.
    const names = html => only(`<form>${html}</form>`).fields.map(field => field.name);
    assert.deepEqual(names('<input value="kim.minji"><input type=password value="quiet harbour">'), ['', '']);
    assert.deepEqual(names('<textarea>quiet harbour</textarea><input>'), ['', '']);
    assert.deepEqual(names('<label>Remarks<textarea>quiet harbour</textarea></label>'), ['Remarks']);
    assert.deepEqual(names('<textarea aria-label=Remarks>quiet harbour</textarea>'), ['Remarks']);
    assert.deepEqual(names('<div><textarea readonly>quiet harbour</textarea></div><input>'), ['']);
});

test('the button is the one that Enter presses', () => {
    const button = html => only(html).button?.name;
    const field = '<label>Password<input id=word type=password></label>';
    assert.equal(button(`<form>${field}<button type=button>Help</button><button>Send</button><button>Send later</button></form>`), 'Send');
    assert.equal(button(`<form>${field}<input type=submit value="Send it"></form>`), 'Send it');
    assert.equal(button(`<form>${field}<input type=image alt="Go on"></form>`), 'Go on');
    assert.equal(button(`<form>${field}<button disabled>Send</button></form>`), 'Send', 'it can be pressed once the field is filled in');
    assert.equal(button(`<button form=there>Send</button><form id=there>${field}</form><button>Another</button>`), 'Send', 'one outside that names the form');
    assert.equal(button(`<form>${field}<button type=button>Send</button></form>`), 'Send', 'the only one there is');
    assert.equal(button(`<form>${field}<div role=button>Send</div></form>`), 'Send');
    // None that can be told, or pressed.
    assert.equal(button(`<form>${field}</form>`), undefined);
    assert.equal(button(`<form>${field}<button style="display:none">Send</button><button type=button>Draw</button></form>`), undefined);
    assert.equal(button(`<form>${field}<button type=button>Draw</button><button type=button>Send</button></form>`), undefined);
    assert.equal(button(`<form>${field}<button type=reset>Clear</button></form>`), undefined);
    // One that shows the letters of the box, which the page forgot to call no submit button.
    assert.equal(button(`<form><input type=password at="10 10 300 24"><button at="280 12 20 20">Show</button><button at="10 50 300 24">Send</button></form>`), undefined);
    assert.equal(button(`<form>${field}<button aria-pressed=false>Show</button><button>Send</button></form>`), undefined);
    // A form around a whole page, whose first button is for a search.
    const whole = only(`<form><input type=search><button>Search</button><label>User name<input></label>${field}<button>Sign in</button></form>`);
    assert.deepEqual(brief(whole), ['username: User name', 'password: Password', 'no button']);
});

test('where a form sends is told when it names an address', () => {
    const sends = html => only(html).sendsTo;
    assert.equal(sends('<form><input type=password><button>Go</button></form>'), '');
    assert.equal(sends('<form action="/session?token=abc#top"><input type=password><button>Go</button></form>'), 'https://site.example/session');
    assert.equal(sends('<form action="https://elsewhere.example/take"><input type=password><button>Go</button></form>'), 'https://elsewhere.example/take');
    assert.equal(sends('<form action="/a"><input type=password><button formaction="https://elsewhere.example/b">Go</button></form>'), 'https://elsewhere.example/b');
    assert.equal(sends('<form action="javascript:void(0)"><input type=password><button>Go</button></form>'), '');
    assert.equal(sends('<form action="mailto:desk@site.example"><input type=password><button>Go</button></form>'), 'mailto:desk@site.example');
    // The address of the page is told as it is: a page without https is for the harness to turn down.
    assert.equal(only(page('<form><input type=password></form>', {href: 'http://site.example/enter'})).url, 'http://site.example/enter');
});

test('fields without a form belong together with the one button after them', () => {
    const found = html => forms(html).map(brief);
    const user = '<div><label>User name<input></label></div>', word = '<label>Password<input id=word type=password></label>';
    assert.deepEqual(found(`<div>${user}<div>${word}</div><button>Sign in</button></div>`), [['username: User name', 'password: Password', '[Sign in]']]);
    assert.deepEqual(found(`<div>${user}<div>${word}</div><div onclick>Sign in</div></div>`), [['username: User name', 'password: Password', '[Sign in]']]);
    // A button for the letters beside the box, and one that empties the other.
    assert.deepEqual(found(`<div><div row><label>User name<input></label><button>Empty</button></div><div row>${word}<button>Show</button></div><button type=submit>Sign in</button></div>`),
        [['username: User name', 'password: Password', '[Sign in]']]);
    assert.deepEqual(found(`<div>${user}<div row>${word}<button aria-controls=word>Show</button></div><button>Sign in</button></div>`), [['username: User name', 'password: Password', '[Sign in]']]);
    assert.deepEqual(found(`<div>${user}<div row>${word}<button>Show</button></div><button>Sign in</button></div>`), [['username: User name', 'password: Password', 'no button']], 'it cannot be told');
    assert.deepEqual(found(`<div><div row>${word}<button>Show</button></div></div>`), [['password: Password', 'no button']]);
    assert.deepEqual(found(`<div>${user}<div>${word}</div><button>Sign in</button><button>Make an account</button></div>`), [['username: User name', 'password: Password', 'no button']]);
    assert.deepEqual(found(`<div>${user}<div>${word}</div></div>`), [['username: User name', 'password: Password', 'no button']]);
    // One field beside its button, and a search of the page's own.
    assert.deepEqual(found('<main><div row><label>Voucher<input></label><button>Use it</button></div></main>'), [['other: Voucher', '[Use it]']]);
    assert.deepEqual(found(`<div><div row><input type=search aria-label=Find><button>Find</button></div><div>${user}<div>${word}</div><button>Sign in</button></div></div>`),
        [['other: Find', 'no button'], ['username: User name', 'password: Password', '[Sign in]']]);
    // Two parts of a page, each with its own.
    assert.deepEqual(found(`<section>${user}${word}<button>Sign in</button></section><section>${user}<label>Mail<input></label><button>Make an account</button></section>`),
        [['username: User name', 'password: Password', '[Sign in]'], ['other: User name', 'other: Mail', '[Make an account]']]);
});

test('two forms on a page are two, each with its own number', () => {
    const found = forms('<form><input type=password><button>Sign in</button></form><form><input type=email><input type=password autocomplete="new-password"><button>Make an account</button></form>');
    assert.deepEqual(found.map(form => form.button.name), ['Sign in', 'Make an account']);
    const numbers = found.flatMap(form => [form.id, form.button.id, ...form.fields.map(field => field.id)]);
    assert.equal(new Set(numbers).size, numbers.length);
});

test('a form in shadow trees is one form', () => {
    const field = (label, type) => `<x-field><template shadow><label>${label}<input type=${type}></label></template></x-field>`;
    const button = '<x-button><template shadow><button><slot></slot></button></template>Sign in</x-button>';
    // Each field in a tree of its own, and all of it in one.
    for (const html of [`<form>${field('User name', 'text')}${field('Password', 'password')}${button}</form>`, `<div>${field('User name', 'text')}${field('Password', 'password')}${button}</div>`,
        `<x-app><template shadow><form><label>User name<input></label><label>Password<input type=password></label><button>Sign in</button></form></template></x-app>`]) {
        const form = only(html);
        assert.deepEqual(form.fields.map(({kind, name}) => [kind, name]), [['username', 'User name'], ['password', 'Password']], html);
        assert.ok(form.button, html);
    }
    // What a page puts into a slot stands where the slot is.
    assert.deepEqual(brief(only('<x-card><template shadow><form-part><slot></slot></form-part></template><form><label>Key<input type=password></label><button>Save</button></form></x-card>')), ['password: Key', '[Save]']);
});

test('a form in a frame of the same site is told with both addresses', () => {
    const inner = '{form}{label}Password{input type=password}{/label}{button}Go{/button}{/form}';
    const form = only(`<iframe src="https://site.example/part">${inner}</iframe>`);
    assert.deepEqual([form.url, form.page, brief(form)], ['https://site.example/part', 'https://site.example/enter', ['password: Password', '[Go]']]);
    assert.equal(only(`<iframe>${inner}</iframe>`).url, 'https://site.example/enter', 'one the page wrote itself');
    assert.deepEqual(forms(`<iframe style="display:none">${inner}</iframe><iframe other>${inner}</iframe>`), []);
});

test('a code in a row of boxes is one field', () => {
    const boxes = (count, own = '') => `<div row role=group aria-label="Six digits">${'<input maxlength=1 inputmode=numeric aria-label=Digit>'.repeat(count)}</div>${own}<button>Check</button>`;
    const [row] = only(`<form>${boxes(6)}</form>`).fields;
    assert.deepEqual([row.kind, row.name, row.boxes, row.holds], ['code', 'Six digits', 6, 0]);
    assert.deepEqual(brief(only(`<div>${boxes(6)}</div>`)), ['code: Six digits', '[Check]']);
    // The first box takes the whole code when it is pasted; and boxes that say themselves what they are.
    const sized = (own, at) => `<input ${own} at="${10 + 40 * at} 10 30 24">`;
    assert.equal(only(`<form>${sized('maxlength=6', 0)}${[1, 2, 3, 4, 5].map(at => sized('maxlength=1', at)).join('')}</form>`).fields[0].boxes, 6);
    assert.equal(only(`<form>${[0, 1, 2, 3].map(at => sized('autocomplete=one-time-code', at)).join('')}</form>`).fields[0].boxes, 4);
    // A number that is shown as dots is no code.
    assert.equal(only(`<form>${[0, 1, 2, 3].map(at => sized('type=password maxlength=1', at)).join('')}</form>`).fields[0].kind, 'password');
    // Two boxes, the parts of a date, a name before the boxes, and boxes below each other are what they are.
    assert.equal(only(`<form>${boxes(2)}</form>`).fields.length, 2);
    assert.equal(only('<form><div row><input maxlength=2><input maxlength=2><input maxlength=4></div></form>').fields.length, 3);
    assert.deepEqual(only(`<form><div row><input at="10 10 300 24">${[8, 9, 10].map(at => sized('maxlength=1', at)).join('')}</div></form>`).fields.map(field => field.boxes), [1, 3]);
    assert.equal(only('<form><input maxlength=1><input maxlength=1><input maxlength=1></form>').fields.length, 3);
});

test('a field without a label has the words before it for a name', () => {
    const name = html => only(`<form>${html}</form>`).fields.at(-1).name;
    assert.equal(name('<div><p>Licence number</p><div><!-- the box --><input></div></div>'), 'Licence number');
    assert.equal(name('<div>Licence number <input></div>'), 'Licence number');
    assert.equal(name('<div><script>let a;</script><p style="display:none">Wrong</p><input placeholder="Licence number"></div>'), 'Licence number');
    assert.equal(name('<div><p>Licence number</p><input name=one></div><div><input name=two></div>'), '', 'those are the words of the field before');
});

test('a form that something else lies over is told so', () => {
    const html = '<form><input type=password><button>Go</button></form><div id=over at="0 0 1 1">Wait</div>';
    let lies = false;
    const found = page(html, {over: (x, y, document) => lies ? document.getElementById('over') : null});
    assert.equal(only(found).covered, false);
    lies = true;
    assert.equal(only(found).covered, true);
    // What a form draws over its own field is a part of it, and what is off the screen can be scrolled to.
    assert.equal(only(page('<form><div id=words>Password</div><input type=password></form>', {over: (x, y, document) => document.getElementById('words')})).covered, false);
    assert.equal(only(page('<form><input type=password at="10 4000 300 24"></form><p id=over>x</p>', {over: (x, y, document) => document.getElementById('over')})).covered, false);
});

test('a field is given the keyboard, emptied, counted and left', () => {
    const tab = page('<form><label>User name<input id=user value="old name"></label><label>Password<input id=word type=password maxlength=8></label><button id=go disabled>Go</button></form>');
    const {fields: [user, word], button} = only(tab);
    const act = (id, act, at) => tab.run('form_field', {id, act, at});
    const heard = [];
    tab.get('user').on.input = el => heard.push(el.value);
    assert.deepEqual(act(user.id, 'enter'), {entered: true, length: 0});
    assert.deepEqual([tab.active().id, heard], ['user', ['']], 'the page hears that it is empty');
    tab.type('kim');
    assert.deepEqual(act(user.id, 'length'), {length: 3, core: 3, open: true, full: false});
    assert.deepEqual(act(word.id, 'enter'), {entered: true, length: 0});
    assert.equal(tab.run('measure').focusId, word.id, 'its number is the one of the page map');
    assert.equal(tab.run('measure').secretField, true);
    tab.type('a-long word');
    assert.deepEqual(act(word.id, 'length'), {length: 8, core: 6, open: true, full: true});
    assert.equal(act(button.id, 'able'), false);
    delete tab.get('go').attributes.disabled;
    assert.equal(act(button.id, 'able'), true);
    act(word.id, 'leave');
    assert.equal(tab.active(), null);
    assert.equal(act(word.id, 'empty').length, 0);
    assert.equal(act(user.id, 'length').length, 3, 'the other stays as it is');
    // One that a page takes no more words in while it looks at what it has.
    tab.get('user').attributes.disabled = '';
    assert.deepEqual([act(user.id, 'length').open, act(user.id, 'enter').entered], [false, false]);
    delete tab.get('user').attributes.disabled;
    // One that takes no keyboard, and one that is gone.
    tab.get('user').on.focus = el => el.blur();
    assert.equal(act(user.id, 'enter').entered, false);
    tab.get('word').style.display = 'none';
    assert.equal(act(word.id, 'length'), null);
    assert.equal(act(9999, 'enter'), null);
    assert.equal(act(9999, 'able'), null);
});

test('a row of boxes is typed on from the first and counted over all', () => {
    const tab = page(`<form><div row>${'<input maxlength=1>'.repeat(4)}</div><button>Check</button></form>`);
    const {fields: [row]} = only(tab);
    for (const [at, digit] of Array.from('4829').entries()) {
        assert.equal(tab.run('form_field', {id: row.id, act: 'enter', at}).entered, true);
        tab.type(digit);
    }
    assert.deepEqual(tab.run('form_field', {id: row.id, act: 'length'}), {length: 4, core: 4, open: true, full: true});
    assert.equal(tab.run('form_field', {id: row.id, act: 'enter', at: 4}).entered, false);
    // Given again, the whole row is emptied first.
    assert.deepEqual(tab.run('form_field', {id: row.id, act: 'enter', at: 0}), {entered: true, length: 0});
});

test('the numbers are those of the page map, also of a field that came since the last look', () => {
    const tab = page('<form><label>User name<input></label><button>Next</button></form><form id=later style="display:none"><label>Password<input type=password></label></form>');
    const numbers = nodes => Object.fromEntries(nodes.filter(node => node.name).map(node => [node.name, node.id]));
    const first = numbers(tab.run('snapshot').page.nodes);
    assert.equal(only(tab).fields[0].id, first['User name']);
    tab.get('later').style.display = 'block';
    const [, later] = forms(tab);
    const second = numbers(tab.run('snapshot').page.nodes);
    assert.equal(later.fields[0].id, second.Password);
    assert.equal(second['User name'], first['User name']);
});
