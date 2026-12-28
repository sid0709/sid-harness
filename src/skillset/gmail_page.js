// Gmail's own page, read where the person's session already is (`gmail.rs`): the threads its list shows for a search, and a
// thread whole from Gmail's print view of it. The platform runs it in a world of its own on a Gmail page it keeps out of
// sight (`Page::site_page`); only what it returns leaves the page. A failure comes back as `{failed}`, in words the run reads.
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

  // A person and an address from "Name <address>", or an address alone.
  const person = (words) => {
    const found = /^\s*"?(.*?)"?\s*<([^>]+)>\s*$/.exec(words || '');
    if (found) return { name: found[1].trim(), email: found[2].trim() };
    const address = (words || '').trim();
    return { name: '', email: address };
  };
  // The people of "A <a@x>, B <b@x>", split at the commas outside quotes and brackets.
  const people = (words) => {
    const parts = [];
    let part = '', quoted = false, bracket = false;
    for (const c of words || '') {
      if (c === '"') quoted = !quoted;
      if (c === '<') bracket = true;
      if (c === '>') bracket = false;
      if (c === ',' && !quoted && !bracket) { parts.push(part); part = ''; } else part += c;
    }
    parts.push(part);
    return parts.map((p) => p.trim()).filter(Boolean).map(person);
  };
  const when = (words) => {
    const parsed = Date.parse((words || '').replace(/[  ]/g, ' ').replace(/ at /, ' '));
    return Number.isNaN(parsed) ? (words || '') : new Date(parsed).toISOString();
  };

  // The body of a message as compact Markdown: links as [words][n] with the addresses under it, as `[n]: address`.
  const markdown = (root) => {
    const links = [];
    const walk = (node) => {
      if (node.nodeType === 3) return node.nodeValue.replace(/\s+/g, ' ');
      if (node.nodeType !== 1) return '';
      const tag = node.tagName.toLowerCase();
      const inner = () => [...node.childNodes].map(walk).join('');
      if (['script', 'style', 'head', 'title', 'meta', 'noscript'].includes(tag)) return '';
      if (tag === 'br') return '\n';
      if (/^h[1-6]$/.test(tag)) return `\n${'#'.repeat(Number(tag[1]))} ${inner().trim()}\n`;
      if (tag === 'li') return `\n- ${inner().trim()}`;
      if (tag === 'tr') return `\n${[...node.children].map((cell) => walk(cell).trim()).filter(Boolean).join(' | ')}\n`;
      if (['p', 'div', 'section', 'article', 'header', 'footer', 'table', 'tbody', 'center', 'ul', 'ol'].includes(tag)) return `\n${inner().trim()}\n`;
      if (tag === 'b' || tag === 'strong') { const words = inner().trim(); return words ? `**${words}**` : ''; }
      if (tag === 'i' || tag === 'em') { const words = inner().trim(); return words ? `*${words}*` : ''; }
      if (tag === 'blockquote') return `\n${inner().trim().split('\n').map((line) => `> ${line}`).join('\n')}\n`;
      if (tag === 'hr') return '\n---\n';
      if (tag === 'img') { const alt = node.getAttribute('alt'); return alt ? `[image: ${alt}]` : ''; }
      if (tag === 'a') {
        const href = node.getAttribute('href') || '';
        const words = inner().trim();
        if (!/^https?:/i.test(href) || !words) return words;
        links.push(href);
        return `[${words}][${links.length}]`;
      }
      return inner();
    };
    let out = walk(root).replace(/[ \t]+\n/g, '\n').replace(/\n[ \t]+/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
    if (links.length) out += `\n\n${links.map((href, at) => `[${at + 1}]: ${href}`).join('\n')}`;
    return out;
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

  if (argument.op === 'thread') {
    // The print view of a thread is one plain page with every message whole; Gmail asks for its account key (`ik`), which
    // its page sets in `GLOBALS` (the tenth item) and in its own links.
    const topLevel = (source) => {
      const items = [];
      let depth = 0, quote = '', escaped = false, item = '';
      for (const c of source) {
        if (quote) {
          item += c;
          if (escaped) escaped = false;
          else if (c === '\\') escaped = true;
          else if (c === quote) quote = '';
          continue;
        }
        if (c === '"' || c === "'") { quote = c; item += c; continue; }
        if (c === '[' || c === '{') { depth += 1; if (depth === 1) continue; }
        if (c === ']' || c === '}') { depth -= 1; if (depth === 0) { items.push(item); break; } }
        if (c === ',' && depth === 1) { items.push(item); item = ''; continue; }
        if (depth >= 1) item += c;
      }
      return items;
    };
    const ik = (() => {
      for (const script of document.querySelectorAll('script')) {
        const source = script.textContent || '';
        const at = source.indexOf('GLOBALS=');
        if (at < 0) continue;
        const value = (topLevel(source.slice(source.indexOf('[', at)))[9] || '').trim().replace(/^["']|["']$/g, '');
        if (/^[0-9a-f]{6,16}$/i.test(value)) return value;
      }
      const found = /[?&]ik=([0-9a-f]{6,16})/i.exec(document.documentElement.innerHTML);
      return found ? found[1] : '';
    })();
    const address = `/mail/u/${uid}/?${ik ? `ik=${ik}&` : ''}view=pt&search=all&permthid=${encodeURIComponent(argument.threadId)}`;
    const response = await fetch(address, { credentials: 'include', cache: 'no-store' });
    if (!response.ok) return { failed: `Gmail's print view of the thread answered HTTP ${response.status}.` };
    const doc = new DOMParser().parseFromString(await response.text(), 'text/html');
    const tables = [...doc.querySelectorAll('table.message')];
    if (!tables.length) {
      return { failed: `Gmail did not show thread ${argument.threadId} for uid ${uid}: it may be another account's (try another uid), or gone. Its address in Gmail is gmail.threadUrl(${uid}, "${argument.threadId}").` };
    }
    const subject = text(doc.querySelector('.maincontent font[size="+1"]')) || text(doc.querySelector('title')).replace(/^Gmail\s*-\s*/, '');
    const messages = tables.map((table) => {
      const own = [...table.rows];
      const head = own[0];
      const from = person(text(head && head.cells[0]));
      const lines = [...table.querySelectorAll('.recipient div')].map(text);
      const field = (label) => {
        const line = lines.find((words) => words.toLowerCase().startsWith(`${label}:`));
        return line ? people(line.slice(label.length + 1)) : [];
      };
      const bodyRow = own.find((row, at) => at >= 1 && row.querySelector('table')) || own[own.length - 1];
      const body = bodyRow ? (bodyRow.querySelector('table td') || bodyRow) : null;
      const attachments = [...table.querySelectorAll('a[href*="view=att"]')].map((link) => ({
        filename: text(link) || 'attachment',
        url: new URL(link.getAttribute('href'), location.href).href,
        inline: false,
      }));
      const message = /permmsgid=(msg-[af]:\d+)/.exec(attachments.length ? attachments[0].url : '');
      return {
        messageId: message ? message[1] : undefined,
        from,
        to: field('to'),
        cc: field('cc'),
        subject,
        timestamp: when(text(head && head.cells[1])),
        body: body ? (argument.bodyFormat === 'raw' ? body.innerHTML : markdown(body)) : '',
        attachments,
      };
    });
    return { threadId: argument.threadId, subject, messages };
  }

  return { failed: `gmail has no ${argument.op}.` };
}
