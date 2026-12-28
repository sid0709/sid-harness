// Gmail's own page, read where the person's session already is (`gmail.rs`): the threads its list shows for a search. The
// platform runs it in a world of its own on a Gmail page it keeps out of sight (`Page::site_page`); only what it returns
// leaves the page. A failure comes back as `{failed}`, in words the run reads.
async (argument) => {
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const text = (node) => (node && node.textContent ? node.textContent : '').replace(/\s+/g, ' ').trim();
  const shown = (node) => !!node && node.getClientRects().length > 0;
  const until = async (test, ms) => {
    const end = Date.now() + ms;
    for (;;) {
      const found = test();
      if (found) return found;
      if (Date.now() > end) return null;
      await sleep(200);
    }
  };
  const uid = Number(argument.uid) || 0;

  // The session is Gmail's, for this account, or there is nothing to read.
  if (location.hostname !== 'mail.google.com') {
    return { signedOut: `Gmail sent its page for uid ${uid} to ${location.hostname}, as it does with no Google login` };
  }
  if (!location.pathname.startsWith(`/mail/u/${uid}/`)) {
    return { failed: `No Google account is signed in at uid ${uid} (Gmail opened ${location.pathname}). Use a uid googleAccounts.list gives.` };
  }
  const app = await until(() => document.querySelector('div[role="main"]'), 15000);
  if (!app) return { failed: 'Gmail did not finish loading its page.' };

  // The list's rows: Gmail's own class for them (`tr.zA`), and the row of each thread's link (`data-thread-id`, which its
  // list has long carried and its add-ons read), so that new class names leave the list readable. Only the rows of the view
  // in sight: Gmail keeps the views it showed before in its page, hidden.
  const ordered = (nodes) => nodes.sort((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
  const rows = () => {
    const found = new Set(document.querySelectorAll('tr.zA'));
    for (const link of document.querySelectorAll('[role="main"] [data-thread-id], [role="main"] [data-legacy-thread-id]')) {
      const row = link.closest('tr, [role="row"]');
      if (row) found.add(row);
    }
    return ordered([...found].filter(shown));
  };
  // Gmail's word that the view has nothing in it ("No matches"): what it writes right after the list of the view in sight,
  // which has no words while a list is there or still loads. Once it stood in a cell of the list (`td.TC`).
  const nothing = () => [...document.querySelectorAll('[role="main"] [gh="tl"] + *, td.TC')].find((node) => shown(node) && !node.closest('[role="contentinfo"]') && (node.innerText || '').trim()) || null;
  const empty = () => !!nothing();
  const bold = (node) => !!node && Number.parseInt(getComputedStyle(node).fontWeight, 10) >= 600;

  const when = (words) => {
    const parsed = Date.parse((words || '').replace(/[  ]/g, ' ').replace(/ at /, ' '));
    return Number.isNaN(parsed) ? (words || '') : new Date(parsed).toISOString();
  };

  // The threads the list in view shows, and where they stand in the whole of what was found.
  const readList = (offset, pageSize) => {
    const results = rows().map((row) => {
      const link = row.querySelector('[data-thread-id]') || row.querySelector('[data-legacy-thread-id]');
      let threadId = (row.querySelector('[data-thread-id]') || { getAttribute: () => '' }).getAttribute('data-thread-id') || '';
      threadId = threadId.replace(/^#/, '');
      const legacy = row.querySelector('[data-legacy-thread-id]');
      if (!threadId && legacy) threadId = `thread-f:${BigInt(`0x${legacy.getAttribute('data-legacy-thread-id')}`)}`;
      const participants = [];
      for (const node of row.querySelectorAll('[email]')) {
        const email = node.getAttribute('email');
        if (email && !participants.some((known) => known.email === email)) participants.push({ name: node.getAttribute('name') || text(node), email });
      }
      // Without Gmail's classes: the subject is the thread's link, the snippet what its cell says after it, the date the
      // last title in the row with a number in it, and a thread not read yet is in bold.
      const subjectNode = row.querySelector('span.bog') || link || row.querySelector('.y6');
      const subject = text(subjectNode);
      let snippet = text(row.querySelector('span.y2'));
      if (!snippet && link) {
        const cell = text(link.closest('td, [role="gridcell"]'));
        snippet = subject && cell.startsWith(subject) ? cell.slice(subject.length) : '';
      }
      const date = row.querySelector('td.xW [title]') || [...row.querySelectorAll('[title]')].reverse().find((node) => /\d/.test(node.getAttribute('title') || '')) || row.querySelector('td.xW');
      return {
        threadId,
        // A thread the person began has an id of another kind (`thread-a:…`), which makes no address: this one does.
        ...(legacy && !threadId.startsWith('thread-f:') ? { legacyId: legacy.getAttribute('data-legacy-thread-id') } : {}),
        subject,
        snippet: snippet.trim().replace(/^[-–—]\s*/, '').trim(),
        timestamp: when(date ? date.getAttribute('title') || text(date) : ''),
        participants,
        isUnread: row.classList.contains('zE') || bold(subjectNode),
        // The newest message of the thread that is no draft, for a look that asks: how an answer that went out is told.
        ...(argument.marks ? { newest: (legacy && legacy.getAttribute('data-legacy-last-non-draft-message-id')) || '' } : {}),
      };
    });
    // No row, and not Gmail's word that nothing matched: the list was not read, which is no empty inbox. What the page
    // holds is counted (never what it says), so that the run's record shows why.
    if (!results.length && !empty()) {
      const count = (selector) => document.querySelectorAll(selector).length;
      return { failed: `Gmail's page out of sight showed no list Sid could read (${count('tr.zA')} Gmail rows, ${count('[role="row"]')} rows in all, ${count('[data-thread-id]')} thread links, view ${location.hash || 'none'}). Try once more; a Gmail tab shows the list.` };
    }
    const range = [...document.querySelectorAll('.Dj')].filter(shown).map((node) => [...node.querySelectorAll('.ts')].map(text)).find((parts) => parts.length >= 2) || [];
    const number = (words) => (words && /\d/.test(words) ? Number(words.replace(/\D/g, '')) : null);
    const end = number(range[1]);
    const total = number(range[2]);
    const hasMore = total !== null ? (end || offset + results.length) < total : results.length >= pageSize;
    return { results, total: total === null ? undefined : total, hasMore };
  };

  // Shows a view of the app (`#search/…`), and waits for its list: rows that were not in view before, or Gmail's word that
  // nothing matched, steady for a moment.
  const show = async (target) => {
    const decoded = (hash) => decodeURIComponent(hash.replace(/\+/g, ' '));
    if (decoded(location.hash) === decoded(target) && (rows().length || empty())) return;
    for (const node of [...rows(), nothing()]) if (node) node.setAttribute('data-sid-seen', '1');
    location.hash = target;
    let last = '';
    let steady = 0;
    const end = Date.now() + 15000;
    while (Date.now() < end) {
      await sleep(250);
      const now = rows();
      const first = now[0] || nothing();
      const fresh = first && !first.hasAttribute('data-sid-seen');
      const key = `${now.length}:${now.map((row) => text(row)).join('|').length}:${!!first}`;
      steady = key === last ? steady + 1 : 0;
      last = key;
      if (fresh && steady >= 2) return;
      // Gmail may draw the new list in the rows it had: past six seconds a steady list is taken as it is. With nothing in
      // sight Gmail is still loading, however steady that is.
      if (first && Date.now() > end - 9000 && steady >= 4) return;
    }
  };

  if (argument.op === 'search') {
    const pageSize = Number(argument.pageSize) || 50;
    const offset = Number(argument.offset) || 0;
    const page = Math.floor(offset / pageSize) + 1;
    const query = encodeURIComponent(argument.query).replace(/%20/g, '+');
    await show(`#search/${query}${page > 1 ? `/p${page}` : ''}`);
    return readList(offset, pageSize);
  }

  return { failed: `gmail has no ${argument.op}.` };
}
