// The test browser's page: one Chromium, driven by one JSON object per line. It is the platform's page and nothing
// more (`sid_harness::browse::Page`, through `tests/chromium.rs`): it hands Chromium the DevTools calls Sid's desktop
// makes on CEF, says what the window knows of a page (whether it left the start page, why its last load failed),
// presses keys, opens pages to read out of sight, and serves the test pages over HTTP. What a look and an action make
// of it is the harness's (`browse::Tab`, with the harness's own page script).

import { readFile } from 'node:fs/promises';
import http from 'node:http';
import path from 'node:path';
import readline from 'node:readline';
import { chromium } from 'playwright';

const browser = await chromium.launch({ channel: 'chrome', headless: true, chromiumSandbox: true });
const context = await browser.newContext({ viewport: { width: 800, height: 600 }, deviceScaleFactor: 1 });

// A page with its DevTools session, and what the window knows of it.
async function open() {
  const page = await context.newPage();
  const session = await context.newCDPSession(page);
  const tab = { page, session, started: false, failure: null, chooser: null };
  session.on('Page.fileChooserOpened', (event) => {
    tab.chooser = event;
  });
  await session.send('Page.enable');
  return tab;
}

const run = await open();
let research = [];

function tabOf(which) {
  if (which === 'run') return run;
  const tab = research[which];
  if (!tab) throw new Error('No such page is read out of sight.');
  return tab;
}

// Goes to `url` as the window would: the page leaves the start page, and a load that fails says why.
async function go(tab, url) {
  tab.started = true;
  const result = await tab.session.send('Page.navigate', { url });
  tab.failure = result.errorText || null;
}

const commands = {
  async serve({ dir }) {
    const root = path.resolve(dir);
    const server = http.createServer(async (request, response) => {
      const name = decodeURIComponent(new URL(request.url, 'http://test').pathname).replace(/^\/+/, '');
      const file = path.resolve(root, name);
      try {
        if (!file.startsWith(root + path.sep)) throw new Error('outside the test pages');
        const body = await readFile(file);
        response.writeHead(200, { 'content-type': file.endsWith('.html') ? 'text/html; charset=utf-8' : 'application/octet-stream' });
        response.end(body);
      } catch {
        response.writeHead(404);
        response.end();
      }
    });
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    return { base: `http://127.0.0.1:${server.address().port}/` };
  },
  async frame({ page }) {
    const tab = tabOf(page);
    const tree = await tab.session.send('Page.getFrameTree');
    return { tree, startPage: !tab.started, loadFailure: tab.failure };
  },
  async cdp({ page, method, params }) {
    return { result: await tabOf(page).session.send(method, params ?? {}) };
  },
  async navigate({ url }) {
    await go(run, url);
    return {};
  },
  async history({ delta }) {
    const { currentIndex, entries } = await run.session.send('Page.getNavigationHistory');
    const entry = entries[currentIndex + delta];
    if (entry) await run.session.send('Page.navigateToHistoryEntry', { entryId: entry.id });
    return {};
  },
  async key({ chord }) {
    await run.page.keyboard.press(chord);
    return {};
  },
  async openResearch({ urls }) {
    await commands.closeResearch();
    research = await Promise.all(urls.map(async (url) => {
      const tab = await open();
      await go(tab, url);
      return tab;
    }));
    return {};
  },
  async closeResearch() {
    await Promise.all(research.map((tab) => tab.page.close()));
    research = [];
    return {};
  },
  async takeChooser() {
    const chooser = run.chooser;
    run.chooser = null;
    return { chooser };
  },
  async close() {
    await browser.close();
    return {};
  },
};

// The harness's side closing its pipe, or asking to close, ends the helper; Playwright ends its Chromium as the process
// exits.
const input = readline.createInterface({ input: process.stdin });
for await (const line of input) {
  if (!line.trim()) continue;
  const request = JSON.parse(line);
  try {
    const reply = await commands[request.cmd](request);
    process.stdout.write(`${JSON.stringify({ id: request.id, ok: true, ...reply })}\n`);
    if (request.cmd === 'close') break;
  } catch (error) {
    process.stdout.write(`${JSON.stringify({ id: request.id, ok: false, error: error.message })}\n`);
  }
}
process.exit(0);
