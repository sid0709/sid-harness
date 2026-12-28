// Gmail's own compose page, out of sight (`gmail/write.rs`), in steps. `ready` waits until the page shows its fields and has
// done its first talk with Gmail's server: it may be run again when Gmail loads its page anew. Then `draft` or `send`, run
// once: it writes the text in, checks that what stands in every field is what was asked for, and only then keeps the message
// or presses Send. `again` has a draft saved once more, when the server does not have it yet. A page whose message went out has
// no Send button any more, so one message is never sent twice. What went wrong comes back as `{failed}`, in words that say
// whether anything was sent.
async (argument) => {
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (test, ms) => {
    const end = Date.now() + ms;
    for (;;) {
      const found = test();
      if (found) return found;
      if (Date.now() > end) return null;
      await sleep(200);
    }
  };
  const squeeze = (words) => (words || '').replace(/[\s\u200b\u00a0]+/g, ' ').trim();
  const not = argument.kind === 'send' ? 'Nothing was sent' : 'No draft was made';
  if (location.hostname !== 'mail.google.com') return { signedOut: `Gmail sent its page to ${location.hostname}, as it does with no Google login` };
  if (!location.pathname.startsWith(`/mail/u/${argument.uid}/`)) return { failed: `${not}: no Google account is signed in at uid ${argument.uid}.` };

  // Hooks that hold in every language: the subject's name, the one place to write in, and the button whose tip names the key
  // that sends (Ctrl+Enter, or the Mac's sign for Command).
  const subject = () => document.querySelector('input[name="subjectbox"]');
  const body = () => document.querySelector('[g_editable="true"]') || document.querySelector('[contenteditable="true"]');
  const send = () => [...document.querySelectorAll('[role="button"][data-tooltip]')].find((node) => /(ctrl|\u2318).{0,3}enter/i.test(node.getAttribute('data-tooltip'))) || null;
  const words = () => squeeze(document.body.innerText).slice(0, 300);

  // Who stands in each field: the people in Gmail's boxes named to, cc and bcc. The line that sums them up while the boxes are
  // folded (`span[email]`) does not say which field a person is in.
  const fields = ['to', 'cc', 'bcc'];
  const people = () => {
    const read = (selector, name) => new Set([...document.querySelectorAll(selector)].map((node) => (node.getAttribute(name) || '').toLowerCase()).filter((one) => one.includes('@')));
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

  if (argument.op === 'ready') {
    const shown = await until(() => subject() && body() && send(), 22000);
    if (shown && (await until(same, 5000))) {
      // On a busy computer the fields stand there well before the page has reached the server. What is written then is kept in
      // the page alone until its next round, a minute later: so its requests are let come to rest first.
      let had = -1;
      let still = 0;
      await until(() => {
        const now = performance.getEntriesByType('resource').length;
        still = now === had ? still + 1 : 0;
        had = now;
        return still >= 4;
      }, 6000);
      return { ready: true };
    }
    const state = shown ? `its recipients are not the ones asked for (${counted()})` : `it did not show its fields (subject ${!!subject()}, text ${!!body()}, send ${!!send()})`;
    return { failed: `${not}: Gmail's compose page out of sight is not ready, ${state}. When this same message was sent before in this run, it is not sent again.` };
  }

  if (!subject() || !body() || !send()) return { failed: `${not}: Gmail's compose page went away.` };
  if (squeeze(subject().value) !== squeeze(argument.subject)) return { failed: `${not}: the subject on Gmail's page is not the one asked for.` };
  const text = squeeze(argument.body);
  const write = (words) => {
    body().focus();
    getSelection().collapse(body(), 0);
    return document.execCommand('insertText', false, words);
  };
  // Gmail saves a message by itself some seconds after its text changed. It says so where the subject stands above the message:
  // that it saves, that it has, and then the subject again. The words are never read, only that they changed twice.
  const heading = () => squeeze(([...document.querySelectorAll('[role="main"] div')].find((node) => !node.firstElementChild && squeeze(node.textContent)) || {}).textContent);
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

  const already = squeeze(body().innerText).startsWith(text);
  let kept = already;
  if (!already && argument.op === 'draft') kept = await saved(() => write(argument.body), 9000);
  else if (!already) write(argument.body);
  if (!(await until(() => squeeze(body().innerText).startsWith(text), 4000))) return { failed: `${not}: Gmail did not take the message's text.` };
  // A page that was still starting may miss the change: it is told again.
  if (argument.op === 'draft' && !kept) kept = await saved(touch, 7000);
  if (!same()) return { failed: `${not}: Gmail's recipients are not the ones asked for (${counted()}).` };

  // What stands in the message, read from the page and not from what was asked for: the run's proof of what it wrote.
  const found = people();
  const holds = { to: [...(found.to.size ? found.to : found.other)], cc: [...found.cc], bcc: [...found.bcc], subject: subject().value, body: body().innerText.trim().slice(0, 4000) };

  if (argument.op === 'draft') return { already, kept, holds };
  const button = send();
  for (const type of ['mouseover', 'mousedown', 'mouseup', 'click']) button.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window, button: 0 }));
  const left = await until(() => !subject() || !send(), 12000);
  return { left: !!left, page: words(), holds };
}
