// Gmail's list, out of sight (`gmail/change.rs`): the rows of the threads asked for, found by a search, and what the list can do
// with them: its star, a button of its toolbar, a label of its menu. `look` tells how each thread stands (unread, starred, its
// labels); `do` ticks the rows and does one thing with all of them. No thread is opened, for that would mark it as read. Gmail
// names its toolbar's buttons by numbers of its own (`act`), the same in every language.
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
  const shown = (node) => !!node && node.getClientRects().length > 0;
  const press = (node) => {
    for (const type of ['mouseover', 'mousedown', 'mouseup', 'click']) node.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window, button: 0 }));
  };
  const squeeze = (words) => (words || '').replace(/\s+/g, ' ').trim();
  if (location.hostname !== 'mail.google.com') return { signedOut: `Gmail sent its page to ${location.hostname}, as it does with no Google login` };
  if (!location.pathname.startsWith(`/mail/u/${argument.uid}/`)) return { failed: `Nothing was changed: no Google account is signed in at uid ${argument.uid}.` };

  const rowOf = (ids) => {
    const link = [...document.querySelectorAll('[data-legacy-thread-id], [data-thread-id]')].find((node) => shown(node) && ids.some((id) => id === node.getAttribute('data-legacy-thread-id') || `#${id}` === node.getAttribute('data-thread-id')));
    return link ? link.closest('tr, [role="row"]') : null;
  };
  const threads = argument.threads;
  const missing = () => threads.map((ids, at) => (rowOf(ids) ? -1 : at)).filter((at) => at >= 0);
  const main = await until(() => document.querySelector('div[role="main"]'), 15000);
  if (!main) return { failed: 'Nothing was changed: Gmail did not finish loading its page.' };
  const target = `#search/${encodeURIComponent(argument.query).replace(/%20/g, '+')}`;
  if (decodeURIComponent(location.hash) !== decodeURIComponent(target)) {
    // The rows of the view before are marked: Gmail shows them on until the new list is there. Rows it goes on with are taken as
    // they are after a while.
    for (const link of document.querySelectorAll('[data-legacy-thread-id], [data-thread-id]')) if (shown(link)) link.closest('tr, [role="row"]')?.setAttribute('data-sid-old', '1');
    location.hash = target;
    await until(() => threads.every((ids) => rowOf(ids) && !rowOf(ids).hasAttribute('data-sid-old')), 5000);
  }
  // Threads that are not in the list by then are not on its first page.
  await until(() => !missing().length, 5000);
  await sleep(200);

  const star = (row) => row.querySelector('.T-KT');
  // Gmail's class for an empty star; the words on it change only some seconds after.
  const starred = (row) => !!star(row) && !star(row).classList.contains('aXw');
  const stand = (row) => ({ unread: row.classList.contains('zE'), starred: starred(row), labels: [...new Set([...row.querySelectorAll('.at')].map((node) => squeeze(node.getAttribute('title') || node.innerText)).filter(Boolean))] });
  if (argument.op === 'look') return { threads: threads.map((ids) => (rowOf(ids) ? stand(rowOf(ids)) : null)) };

  if (missing().length) return { failed: `Nothing was changed: Gmail's list does not show ${missing().length} of the ${threads.length} conversations.`, missing: missing() };
  const rows = () => threads.map(rowOf).filter(Boolean);
  if (argument.what === 'star') {
    for (const row of rows()) if (starred(row) !== argument.on) press(star(row));
    await sleep(500);
    return { done: true };
  }

  const tick = (row) => row.querySelector('[role="checkbox"]');
  const ticked = (row) => tick(row).getAttribute('aria-checked') === 'true';
  // Nothing but the threads asked for may be chosen when the button is pressed.
  for (const box of [...document.querySelectorAll('tr [role="checkbox"][aria-checked="true"]')].filter(shown)) press(box);
  for (const row of rows()) if (!ticked(row)) press(tick(row));
  await sleep(400);
  const chosen = [...document.querySelectorAll('tr [role="checkbox"][aria-checked="true"]')].filter(shown).length;
  if (chosen !== threads.length || !rows().every(ticked)) return { failed: `Nothing was changed: ${chosen} rows were chosen on Gmail's page for ${threads.length} conversations.` };
  const free = () => {
    for (const row of rows()) if (ticked(row)) press(tick(row));
  };
  const bar = (selector) => [...document.querySelectorAll(`[gh="mtb"] ${selector}`)].find(shown);

  if (argument.act) {
    const button = bar(`[act="${argument.act}"]`);
    // A button that is not there or is grey has nothing to do: the threads stand so already, which the look afterwards tells.
    if (!button || button.getAttribute('aria-disabled') === 'true') {
      free();
      return { done: false };
    }
    press(button);
    await sleep(700);
    free();
    return { done: true };
  }

  // A label: the toolbar's last menu holds one part that opens a menu of its own with every label, each with a box to tick.
  const menus = () => [...document.querySelectorAll('[role="menu"]')].filter(shown);
  const labels = () => menus().find((menu) => menu.querySelector('.J-LC[role="menuitemcheckbox"]'));
  const close = () => {
    for (let n = 0; n < 3; n += 1) document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', keyCode: 27, which: 27, bubbles: true }));
    free();
  };
  const more = [...document.querySelectorAll('[gh="mtb"] .nf[role="button"]')].filter(shown).pop();
  if (more) press(more);
  const part = await until(() => menus().flatMap((menu) => [...menu.querySelectorAll('.J-Ph[role="menuitem"]')]).find(shown), 2500);
  if (part) for (const type of ['mouseover', 'mouseenter', 'mousemove']) part.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window }));
  if (!(await until(labels, 2500))) {
    close();
    return { failed: 'Nothing was changed: Gmail\'s page out of sight shows no menu of labels.' };
  }
  const items = () => [...labels().querySelectorAll('.J-LC[role="menuitemcheckbox"]')];
  const wanted = items().find((item) => (item.getAttribute('title') || '').toLowerCase() === argument.label.toLowerCase());
  if (!wanted) {
    const there = items().map((item) => item.getAttribute('title')).filter(Boolean);
    close();
    return { failed: `Nothing was changed: Gmail has no label ${JSON.stringify(argument.label)}. The labels: ${there.join(', ') || 'none'}.` };
  }
  if ((wanted.getAttribute('aria-checked') === 'true') === argument.on) {
    close();
    return { done: false };
  }
  // Its box changes the choice and nothing else; the menu's last part then carries it out.
  press(wanted.querySelector('.J-LC-Jo') || wanted);
  await sleep(300);
  const apply = labels() && [...labels().querySelectorAll('.J-JK[role="menuitem"]')].filter(shown).find((item) => !['14', '78'].includes(item.getAttribute('act')));
  if (apply) press(apply);
  await sleep(700);
  close();
  return { done: true };
}
