// Google Sheets' own editor, on a page out of sight (`google_sheets/tabs.rs`): a sheet is added with the button that adds one, and
// named in its tab, as a person does both. The harness says which sheet and what it is called now; nothing is done to another. What
// went wrong comes back as `{failed}`; that Sheets' server took the change (`kept`) is said, and the proof is the harness's own look.
async (argument) => {
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (test, ms, step = 80) => {
    const end = performance.now() + ms;
    for (;;) {
      const found = test();
      if (found || performance.now() > end) return found;
      await sleep(step);
    }
  };
  if (location.hostname === 'accounts.google.com') return { signedOut: 'Google Sheets asks for a sign-in' };
  const not = 'Nothing was changed';
  if (location.hostname !== 'docs.google.com') return { failed: `${not}: Google Sheets sent its page to ${location.hostname}.` };

  const gid = () => new URLSearchParams(location.hash.slice(1)).get('gid') || new URLSearchParams(location.search).get('gid') || '0';
  const open = () => document.querySelector('.docs-sheet-active-tab .docs-sheet-tab-name');
  const count = () => document.querySelectorAll('.docs-sheet-tab').length;
  const cell = () => (document.querySelector('#t-name-box input, input#t-name-box, .waffle-name-box input, input.waffle-name-box') || {}).value || '';
  // A click before the editor answers is lost, so the cell it stands on and the place it takes its keys at are waited for.
  const ready = () => open() && /^[A-Z]+\d+/.test(cell()) && document.querySelector('.cell-input, iframe.docs-texteventtarget-iframe');
  if (!(await until(ready, 16000))) return { failed: `${not}: Google Sheets' editor did not come up in time.` };
  await sleep(350);

  const answers = [];
  const heard = new PerformanceObserver((list) => answers.push(...list.getEntries().filter((one) => /\/save$/.test(new URL(one.name).pathname))));
  heard.observe({ type: 'resource' });
  const mouse = (node, kind, detail) => {
    const { x, y } = node.getBoundingClientRect();
    node.dispatchEvent(new MouseEvent(kind, { bubbles: true, cancelable: true, view: window, button: 0, buttons: kind === 'mousedown' ? 1 : 0, detail, clientX: x + 5, clientY: y + 5 }));
  };
  const click = (node, times = 1) => {
    mouse(node, 'mouseover', 0);
    for (let n = 1; n <= times; n += 1) for (const kind of ['mousedown', 'mouseup', 'click']) mouse(node, kind, n);
    if (times === 2) mouse(node, 'dblclick', 2);
  };
  const end = (answer) => {
    heard.disconnect();
    return answer;
  };
  const key = (node, name, code) => {
    for (const kind of ['keydown', 'keypress', 'keyup']) node.dispatchEvent(new KeyboardEvent(kind, { key: name, code: name, keyCode: code, which: code, bubbles: true, cancelable: true }));
  };
  // What Sheets says against a name it says in an alert (its other boxes only advertise). The page is kept for the next call, so the
  // alert is closed and the name given up; one that was left from before is closed at the start.
  const alerts = () => [...document.querySelectorAll('.jfk-alert, [role="alertdialog"]')].filter((one) => one.getClientRects().length);
  const close = () => alerts().forEach((one) => click([...one.querySelectorAll('button, [role="button"]')].find((button) => button.innerText.trim()) || one));
  const giveUp = async (name) => {
    const said = alerts()[0]?.innerText.replace(/\s+/g, ' ').trim().slice(0, 160);
    close();
    await sleep(200);
    if (name.isContentEditable) key(name, 'Escape', 27);
    await until(() => alerts().length, 600);
    close();
    return said;
  };
  close();

  if (argument.add) {
    const button = document.querySelector('.docs-sheet-add-button');
    if (!button || button.getAttribute('aria-disabled') === 'true') return end({ failed: `${not}: this account may not add a sheet here.` });
    const before = count();
    const from = gid();
    click(button);
    if (!(await until(() => count() > before && gid() !== from, 5000))) return end({ failed: count() > before ? 'A sheet was added, and it did not open: look at the sheets before you add another.' : `${not}: Google Sheets added no sheet.` });
  } else {
    // No two sheets of a spreadsheet have one name, so its name finds the tab; that it is the sheet meant, its id says once it is open.
    const tab = await until(() => [...document.querySelectorAll('.docs-sheet-tab')].find((one) => one.querySelector('.docs-sheet-tab-name')?.textContent === argument.was), 3000);
    if (!tab) return end({ failed: `${not}: the editor shows no tab named ${JSON.stringify(argument.was)}. A hidden sheet has none.` });
    if (gid() !== argument.gid) click(tab);
    if (!(await until(() => gid() === argument.gid && open()?.textContent === argument.was, 4000))) return end({ failed: `${not}: the sheet that opened is not ${JSON.stringify(argument.was)}.` });
    await sleep(150);
  }
  const added = argument.add ? gid() : undefined;
  const begun = argument.add ? ' The sheet was added under the name Sheets gave it.' : '';

  // The name is written in the tab, which a double click opens for it.
  if (open().textContent !== argument.name) {
    click(open(), 2);
    if (!(await until(() => open()?.isContentEditable, 2500))) return end({ gid: added, failed: `The sheet was not named: its tab takes no name, as when the sheet is protected.${begun}` });
    const name = open();
    name.focus();
    const range = document.createRange();
    range.selectNodeContents(name);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    document.execCommand('insertText', false, argument.name);
    key(name, 'Enter', 13);
    await until(() => alerts().length || (open() && !open().isContentEditable && open().textContent === argument.name), 5000);
    if (alerts().length || open()?.isContentEditable || open()?.textContent !== argument.name) {
      const said = await giveUp(name);
      return end({ gid: added, failed: `The sheet was not named ${JSON.stringify(argument.name)}${said ? `: ${said}` : ''}.${begun}` });
    }
  }
  const kept = await until(() => answers.some((one) => one.responseStatus === 200), 6000);
  return end({ gid: gid(), kept: !!kept });
}
