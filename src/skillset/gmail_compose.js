// Gmail's own place to write in, out of sight (`gmail/write.rs`, `gmail/answer.rs`), in steps: its compose page for a new message, or
// the box Gmail opens in a thread for an answer (`answer`: reply, all, forward). `ready` waits until the page shows its fields and
// has done its first talk with Gmail's server, opens the box of an answer, and tells who the message goes to: it may be run again
// when Gmail loads its page anew. `attach` hands it files, and `attached` tells which of them are up. Then `draft` or `send`, run
// once: it writes the text in, checks that what stands in every field is what was asked for, and only then keeps the message or
// presses Send. `again` has a draft saved once more, when the server does not have it yet. A message that went out leaves no Send
// button behind, so one message is never sent twice. What went wrong comes back as `{failed}`, in words that say whether anything
// was sent.
async (argument) => {
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (test, ms) => {
    const end = Date.now() + ms;
    for (;;) {
      const found = test();
      if (found) return found;
      if (Date.now() > end) return null;
      await sleep(150);
    }
  };
  const squeeze = (words) => (words || '').replace(/[\s\u200b\u00a0]+/g, ' ').trim();
  const shown = (node) => !!node && node.getClientRects().length > 0;
  const press = (node) => {
    for (const type of ['mouseover', 'mousedown', 'mouseup', 'click']) node.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window, button: 0 }));
  };
  const not = argument.kind === 'send' ? 'Nothing was sent' : 'No draft was made';
  if (location.hostname !== 'mail.google.com') return { signedOut: `Gmail sent its page to ${location.hostname}, as it does with no Google login` };
  if (!location.pathname.startsWith(`/mail/u/${argument.uid}/`)) return { failed: `${not}: no Google account is signed in at uid ${argument.uid}.` };

  // Hooks that hold in every language: the subject's name, the one place to write in, and the button whose tip names the key
  // that sends (Ctrl+Enter, or the Mac's sign for Command). The box is the smallest part of the page that holds all three.
  const sends = (part) => [...part.querySelectorAll('[role="button"][data-tooltip]')].find((node) => /(ctrl|\u2318).{0,3}enter/i.test(node.getAttribute('data-tooltip'))) || null;
  const box = () => {
    const places = [...document.querySelectorAll('[g_editable="true"], [contenteditable="true"]')];
    for (let part = places.find(shown) || places[0]; part; part = part.parentElement) if (part.querySelector('input[name="subjectbox"]') && sends(part)) return part;
    return null;
  };
  // An answer is looked at within its box, for the thread around it has names and files of its own.
  const scope = () => (argument.answer && box()) || document;
  const within = (selector) => scope().querySelector(selector);
  const subject = () => within('input[name="subjectbox"]');
  const body = () => within('[g_editable="true"]') || within('[contenteditable="true"]');
  const words = () => squeeze(document.body.innerText).slice(0, 300);
  // The message's own words: what stands before the mail it quotes, without the signature. They are compared by their letters, for
  // the page draws spaces and lines its own way.
  const letters = (text) => (text || '').replace(/[\s\u200b\u00a0]+/g, '');
  const quote = () => [...body().children].find((node) => node.matches('.gmail_quote, .gmail_quote_container') || node.querySelector('.gmail_quote'));
  const before = () => {
    const part = document.createRange();
    part.setStart(body(), 0);
    if (quote()) part.setEndBefore(quote());
    else part.setEnd(body(), body().childNodes.length);
    return part;
  };
  const signature = '.gmail_signature, .gmail_signature_prefix, [data-smartmail="gmail_signature"]';
  const mine = () => {
    const part = before().cloneContents();
    for (const node of part.querySelectorAll(signature)) node.remove();
    return letters(part.textContent);
  };
  const asked = letters(argument.body);
  // Whether the box holds a draft that stands in the conversation, by the words the print view has of those (`drafts`). Gmail puts words
  // of its own into an empty box ("Press / for Help me write"), which go when something is written there: they are no draft's.
  const drafts = argument.drafts || [];
  const stands = () => {
    const plain = (text) => text.replace(/[^\p{L}\p{N}]+/gu, '');
    const has = mine();
    return !!has && (!plain(has) || (drafts.length > 0 && has.length > 60) || drafts.some((words) => plain(words).includes(plain(has).slice(0, 200))));
  };
  // Gmail's own number for what is written in the box: the box that was made ready is the one that is written into and sent.
  const number = () => within('input[name="draft"]')?.value || '';

  // Who stands in each field: the people in Gmail's boxes named to, cc and bcc. The line that sums them up while the boxes are
  // folded (`span[email]`) does not say which field a person is in.
  const fields = ['to', 'cc', 'bcc'];
  const people = () => {
    const read = (selector, name) => new Set([...scope().querySelectorAll(selector)].map((node) => (node.getAttribute(name) || '').toLowerCase()).filter((one) => one.includes('@')));
    return { ...Object.fromEntries(fields.map((field) => [field, read(`div[name="${field}"] [data-hovercard-id]`, 'data-hovercard-id')])), other: read('span[email]', 'email') };
  };
  const key = (list) => [...new Set([...list].map((one) => one.toLowerCase()))].sort().join(',');
  const same = () => {
    const found = people();
    if (fields.some((field) => found[field].size)) return fields.every((field) => key(found[field]) === key(argument[field]));
    // With no box read, only a message to plain recipients can be told: a hidden copy must never be taken for an open one.
    return !argument.cc.length && !argument.bcc.length && key(found.other) === key(argument.to);
  };
  const counted = () => {
    const found = people();
    return `${fields.map((field) => `${field} ${found[field].size} of ${argument[field].length}`).join(', ')}, summed up ${found.other.size}`;
  };
  // The files that hang on the message, and those of them still on their way up.
  const files = () => [...scope().querySelectorAll('.dL')].map((node) => ({ name: squeeze((node.querySelector('.vI') || node).innerText), up: !!node.querySelector('a.dO') && !node.querySelector('[role="progressbar"]') }));

  // On a busy computer the fields stand there well before the page has reached the server. What is written then is kept in the
  // page alone until its next round, a minute later: so its requests are let come to rest first.
  const rest = async () => {
    let had = -1;
    let still = 0;
    await until(() => {
      const now = performance.getEntriesByType('resource').length;
      still = now === had ? still + 1 : 0;
      had = now;
      return still >= 4;
    }, 6000);
  };
  // The page bears the thread's sign once an answer was asked for in it: the box that comes is this message's own, however late. The
  // sign goes when the message is done: what stands there from then on is a draft like any other, and a later answer is not written
  // into it. (Two answers of one run went out as one mail, 2026-12-28.)
  const own = (sign) => (sign === undefined ? document.body.getAttribute('data-sid-answer') === argument.thread : document.body.setAttribute('data-sid-answer', sign));
  // Puts people into a field of the box as a hand does: the address, then Enter, which makes a name of it.
  const address = async (field, list) => {
    // The line that sums the people up unfolds when the keyboard comes to it; the links for copies stand beside the field it opens.
    for (const way of ['.aoD.hl', { cc: '.gQ.pE', bcc: '.gQ.pB' }[field]]) {
      const link = way && within(way);
      if (shown(within(`div[name="${field}"]`)) || !shown(link)) continue;
      link.focus();
      press(link);
      await until(() => shown(within(`div[name="${field}"]`)) || !shown(link), 2000);
      await sleep(150);
    }
    for (const one of list) {
      if (people()[field].has(one.toLowerCase())) continue;
      const input = within(`div[name="${field}"] input`);
      if (!input) return;
      input.focus();
      document.execCommand('insertText', false, one);
      await sleep(150);
      for (const type of ['keydown', 'keypress', 'keyup']) input.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, cancelable: true }));
      await until(() => people()[field].has(one.toLowerCase()), 2500);
    }
  };

  // An answer that was opened here and did not go out is taken away again: no half of it stays in the conversation.
  const back = async (why) => {
    const bin = within('.oh');
    if (argument.answer && own() && shown(bin)) {
      press(bin);
      await until(() => !box(), 3000);
    }
    return { failed: `${not}: ${why}` };
  };
  if (argument.op === 'ready' && argument.answer) {
    // The links Gmail puts under the last message of a thread, by its classes for them: they stand there when no answer is open.
    const links = { reply: '.ams.bkH', all: '.ams.bkI', forward: '.ams.bkG' };
    const link = (kind) => [...document.querySelectorAll(links[kind])].find(shown);
    const last = Date.now() + 31000;
    // The thread is opened from its row on the page that shows the lists, by a search when it is not in view: Gmail takes the
    // address of a thread only while it loads, and to load it anew costs many seconds. The page bears the sign of the thread it
    // shows; what stood there before is marked, not to be taken for the new view.
    const here = () => document.body.getAttribute('data-sid-thread') === `${argument.thread} ${location.hash}`;
    if (!here()) {
      const row = () => [...document.querySelectorAll('[data-legacy-thread-id], [data-thread-id]')].find((node) => shown(node) && argument.ids.some((id) => id === node.getAttribute('data-legacy-thread-id') || `#${id}` === node.getAttribute('data-thread-id')));
      const old = 'data-sid-left';
      const parts = () => [...document.querySelectorAll('.ams, [g_editable="true"]')].filter(shown);
      await until(() => document.querySelector('div[role="main"]'), 20000);
      await until(row, 400);
      if (!row()) location.hash = `#search/${encodeURIComponent(argument.query).replace(/%20/g, '+')}`;
      if (!(await until(row, last - Date.now() - 9000))) return { failed: `${not}: Gmail did not list the conversation out of sight. It may have been deleted, or the id is another account's.` };
      await sleep(200);
      for (const node of parts()) node.setAttribute(old, '1');
      own('');
      const list = location.hash;
      const known = { legacy: row().getAttribute('data-legacy-thread-id') || '', newest: row().getAttribute('data-legacy-last-non-draft-message-id') || '' };
      press(row().closest('tr, [role="row"]') || row());
      const came = await until(() => location.hash !== list && parts().some((node) => !node.hasAttribute(old)), last - Date.now() - 4000);
      if (!came) return { failed: `${not}: Gmail did not show the conversation out of sight.` };
      await sleep(200);
      document.body.setAttribute('data-sid-thread', `${argument.thread} ${location.hash}`);
      document.body.setAttribute('data-sid-row', JSON.stringify(known));
    }
    // An answer is written into a box that Gmail opens for it and into no other: a draft that stands in the conversation may be one to
    // somebody else, with files of its own (a reply was written over a forward, and went where that was to go, 2026-12-28). One that
    // holds the very words asked for is taken as it stands, one that is given up (`over`) is thrown away first, and any other is the
    // person's. It may show later than the links under the mail.
    let stood = false;
    // A box that an earlier call opened and did not finish has that call's people in it.
    if (argument.first && box() && own() && !stands()) await back('');
    for (let round = 0; ; round += 1) {
      await until(() => box() || (!(argument.standing && !round) && (link('reply') || link('forward'))), argument.standing && !round ? 12000 : 5000);
      if (box() && own() && !stands()) break;
      if (box()) {
        own('');

        if (!argument.over && asked && mine() === asked) {
          stood = true;
          break;
        }
        const says = JSON.stringify(squeeze(before().toString()).slice(0, 120));
        if (!argument.over) return { failed: `${not}: this conversation already holds a draft of an answer, which begins ${says}. To throw it away and write this one, call again with over: true.` };
        const bin = within('.oh');
        if (round > 3 || !shown(bin)) return { failed: `${not}: the draft that stands in this conversation, which begins ${says}, could not be taken away.` };
        press(bin);
        await until(() => !box(), 4000);
        await sleep(300);
        continue;
      }
      const button = link(argument.answer) || (argument.answer === 'all' ? link('reply') : null);
      if (!button) return { failed: `${not}: Gmail offers no such answer to this conversation.` };
      // Gmail fetches what the box needs at the first press: on a busy computer that takes a while, and a press may go by unheard.
      if (!own() || shown(link(argument.answer))) press(button);
      own(argument.thread);
      if (!(await until(box, last - Date.now()))) return { failed: `${not}: Gmail opened no box for the answer yet.` };
      await sleep(400);
    }
    for (const field of fields) if ((argument[field] || []).length) await address(field, argument[field]);
    const found = people();
    const missing = fields.flatMap((field) => (argument[field] || []).filter((one) => !found[field].has(one.toLowerCase())));
    if (missing.length) return back(`Gmail did not take ${missing.join(', ')} as an address.`);
    if (!fields.some((field) => found[field].size)) return back('Gmail names nobody the answer goes to.');
    await rest();
    document.body.setAttribute('data-sid-box', number());
    return { ready: true, stood, ...JSON.parse(document.body.getAttribute('data-sid-row') || '{}'), ...Object.fromEntries(fields.map((field) => [field, [...found[field]]])), subject: subject().value, files: files().map((file) => file.name) };
  }

  if (argument.op === 'ready') {
    const there = await until(box, 22000);
    if (there && (await until(same, 5000))) {
      await rest();
      return { ready: true };
    }
    const state = there ? `its recipients are not the ones asked for (${counted()})` : `it did not show its fields (subject ${!!subject()}, text ${!!body()}, send ${!!sends(document)})`;
    return { failed: `${not}: Gmail's compose page out of sight is not ready, ${state}. When this same message was sent before in this run, it is not sent again.` };
  }

  if (!box()) return { failed: `${not}: Gmail's compose page went away.` };
  if (argument.answer && document.body.getAttribute('data-sid-box') !== number()) return { failed: `${not}: another draft stands in Gmail's page now than the one that was made ready.` };

  if (argument.op === 'attach') {
    const input = within('input[type="file"]');
    if (!input) return { failed: `${not}: Gmail's page takes no file here.` };
    const bag = new DataTransfer();
    for (const file of argument.files) bag.items.add(new File([Uint8Array.from(atob(file.data), (sign) => sign.charCodeAt(0))], file.name, { type: file.type }));
    input.files = bag.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
    return { given: argument.files.length };
  }
  if (argument.op === 'attached') {
    const up = () => argument.names.every((name) => files().some((file) => file.up && file.name === squeeze(name)));
    await until(up, 20000);
    return { all: up(), there: files().map((file) => file.name) };
  }

  if (squeeze(subject().value) !== squeeze(argument.subject)) return back('the subject on Gmail\u2019s page is not the one asked for.');
  const write = (what) => {
    body().focus();
    getSelection().collapse(body(), 0);
    return document.execCommand('insertText', false, what);
  };
  // Gmail saves a message by itself some seconds after its text changed. It says so where the subject stands above a new message,
  // and beside the buttons of an answer: that it saves, that it has. The words are never read, only that they changed twice.
  const heading = () => squeeze((argument.answer ? within('.oG') : [...document.querySelectorAll('[role="main"] div')].find((node) => !node.firstElementChild && squeeze(node.textContent)) || {})?.textContent);
  const title = heading();
  const saved = async (change, ms) => {
    const said = [];
    const look = () => {
      const now = heading();
      if (now && now !== (said[said.length - 1] || title)) said.push(now);
    };
    const seen = new MutationObserver(look);
    seen.observe(document.body, { subtree: true, childList: true, characterData: true });
    change();
    const done = await until(() => {
      look();
      return said.length >= 2;
    }, ms);
    seen.disconnect();
    return !!done;
  };
  // A blank put in and taken out again: a change of the message that leaves it as it was.
  const touch = () => {
    write(' ');
    document.execCommand('delete');
  };
  if (argument.op === 'again') return { kept: await saved(touch, 7000) };

  const already = !asked || mine() === asked;
  // Gmail's words in an empty box go once something is written, and may take along what was put beside them: they go first.
  if (!already && (own() || !argument.answer)) {
    for (const node of [...body().childNodes]) if (node !== quote() && letters(node.textContent) && !(node.nodeType === 1 && (node.matches(signature) || node.querySelector(signature)))) node.remove();
  }
  let kept = already;
  if (!already && argument.op === 'draft') kept = await saved(() => write(argument.body), 9000);
  else if (!already) write(argument.body);
  if (!(await until(() => !asked || mine() === asked, 4000))) return back('what stands in Gmail\u2019s box is not the text that was asked for, and nothing else.');
  // A page that was still starting may miss the change: it is told again.
  if (argument.op === 'draft' && !kept) kept = await saved(touch, 7000);
  if (!same()) return back(`Gmail\u2019s recipients are not the ones asked for (${counted()}).`);
  const hanging = files().filter((file) => file.up).map((file) => file.name);
  const lost = (argument.names || []).filter((name) => !hanging.includes(squeeze(name)));
  if (lost.length) return back(`Gmail did not take the file ${lost.join(', ')}.`);

  // What stands in the message, read from the page and not from what was asked for: the run's proof of what it wrote.
  const found = people();
  const holds = { to: [...(found.to.size ? found.to : found.other)], cc: [...found.cc], bcc: [...found.bcc], subject: subject().value, body: body().innerText.trim().slice(0, 4000), files: hanging };

  if (argument.answer) own('');
  if (argument.op === 'draft') return { already, kept, holds };
  press(sends(scope()));
  // Gmail says that it went with links to undo it and to see it, which it names itself; the box of an answer goes away.
  const left = await until(() => !box() || shown(document.querySelector('#link_undo, #link_vsm')), 12000);
  return { left: !!left, page: words(), holds };
}
