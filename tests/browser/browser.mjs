// The test browser's page: one Chromium, driven by one JSON object per line. It is the platform's page and nothing
// more (`sid_harness::browse::Page`, through `tests/chromium.rs`): it hands Chromium the DevTools calls Sid's desktop
// makes on CEF, says what the window knows of a page (whether it left the start page, why its last load failed),
// presses keys, opens pages to read out of sight, and serves the test pages over HTTP. What a look and an action make
// of it is the harness's (`browse::Tab`, with the harness's own page script).
//
// A test reaches no site: every request to one is answered from its fixtures. With `--web` the pages are the web's own,
// for a benchmark (`examples/benchmark`). `--size=1376x910` is the page's size, and `--window` shows the browser. One
// Chromium can have the pages of several helpers, as an app's window has the tabs of several runs: the first is started
// with `--shared` and says where it is (`shared`), and the others with `--in=` and that address.

import { readFile } from 'node:fs/promises';
import http from 'node:http';
import path from 'node:path';
import readline from 'node:readline';
import { chromium } from 'playwright';

import { Asked } from './asked.mjs';
import { evaluateIn, listFrames } from './frames.mjs';
import { RunTabs } from './tabs.mjs';

// How long Chromium is given to answer one request: a page that hangs is told of, and the run goes on.
const ANSWER_WAIT = 45_000;
const after = (ms) => new Promise((resolve) => { setTimeout(resolve, ms).unref(); });

const web = process.argv.includes('--web');
const said = (name) => process.argv.find((argument) => argument.startsWith(`--${name}=`))?.slice(`--${name}=`.length);
const [width, height] = (said('size') ?? '800x600').split('x').map(Number);

const launch = { channel: 'chrome', headless: !process.argv.includes('--window'), chromiumSandbox: true };
const shared = process.argv.includes('--shared') ? (await chromium.launchServer(launch)).wsEndpoint() : said('in');
const browser = shared ? await chromium.connect(shared) : await chromium.launch(launch);
const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 1 });

// A page with its DevTools session, and what the window knows of it.
async function attach(page) {
  const session = await context.newCDPSession(page);
  const tab = { page, session, started: false, failure: null, chooser: null, loading: false, frames: null };
  session.on('Page.fileChooserOpened', (event) => {
    tab.chooser = event;
  });
  await session.send('Page.enable');
  const main = (await session.send('Page.getFrameTree')).frameTree.frame.id;
  tab.asked = new Asked(session, main);
  await session.send('Network.enable');
  session.on('Page.frameStartedLoading', ({ frameId }) => { if (frameId === main) tab.loading = true; });
  session.on('Page.frameStoppedLoading', ({ frameId }) => { if (frameId === main) tab.loading = false; });
  return tab;
}

const open = async () => attach(await context.newPage());

const tabs = new RunTabs({ open, attach, go });
await tabs.start();
let research = [];
// What pages sent to the server of the test pages, which takes a while to answer.
const sent = [];
const SENDING = 400;

// The sites a skill's page and requests reach in a test: answered from the fixtures the test gives, never from the network.
// A page of such a site is fulfilled as if it came from there (its origin, its cookies, its storage), and each request it
// served is kept for the test to read.
const fixtures = [];
const served = [];
const fixtureFor = (method, url) => fixtures
  .filter((fixture) => (fixture.method === method || fixture.method === '*') && url.startsWith(fixture.url))
  .sort((a, b) => b.url.length - a.url.length)[0];
const cors = (origin, requested) => (origin ? {
  'access-control-allow-origin': origin,
  'access-control-allow-credentials': 'true',
  'access-control-allow-headers': requested || '*',
  'access-control-allow-methods': 'GET, POST, PUT, PATCH, DELETE, OPTIONS',
} : {});
const answerFromFixtures = async (route) => {
  const request = route.request();
  const headers = await request.allHeaders();
  if (request.method() === 'OPTIONS') {
    await route.fulfill({ status: 204, headers: cors(headers.origin, headers['access-control-request-headers']) });
    return;
  }
  served.push({ method: request.method(), url: request.url(), headers, body: request.postData() || '' });
  const fixture = fixtureFor(request.method(), request.url());
  if (!fixture) {
    await route.fulfill({ status: 404, body: `no fixture for ${request.method()} ${request.url()}` });
    return;
  }
  if (fixture.delay) await after(fixture.delay);
  await route.fulfill({ status: fixture.status, contentType: fixture.contentType, headers: cors(headers.origin), body: fixture.body });
};
if (!web) await context.route((url) => !url.href.startsWith('http://127.0.0.1'), answerFromFixtures);

// The pages of sites kept out of sight for the skills, by origin.
const sitePages = new Map();

function tabOf(which) {
  if (which === 'run') return tabs.here();
  const tab = research[which];
  if (!tab) throw new Error('No such page is read out of sight.');
  return tab;
}

// Goes to `url` as the window would: the page leaves the start page, and a load that fails says why. A site that is slow to
// answer holds up nothing else: the look waits for its page.
async function go(tab, url) {
  tab.started = true;
  tab.failure = null;
  const fail = (why) => { tab.failure = why; };
  const answered = tab.session.send('Page.navigate', { url }).then(({ errorText, isDownload }) => {
    if (errorText && !isDownload) fail(errorText);
  }, (error) => fail(error.message));
  await Promise.race([answered, after(5_000)]);
}

const commands = {
  // Another tab comes to the front, and no page is told that it has the keyboard when it has not.
  async behind() {
    await tabOf('run').session.send('Emulation.setFocusEmulationEnabled', { enabled: false });
    await (await context.newPage()).bringToFront();
    return {};
  },
  async serve({ dir }) {
    const root = path.resolve(dir);
    const server = http.createServer(async (request, response) => {
      const name = decodeURIComponent(new URL(request.url, 'http://test').pathname).replace(/^\/+/, '');
      const file = path.resolve(root, name);
      if (request.method === 'POST') {
        const parts = [];
        for await (const part of request) parts.push(part);
        sent.push(Buffer.concat(parts).toString('utf8'));
        const number = sent.length;
        await after(SENDING);
        response.writeHead(200, { 'content-type': 'application/json' });
        response.end(JSON.stringify({ number }));
        return;
      }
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
  async sent() {
    return { sent };
  },
  async shared() {
    return { shared };
  },
  async frame({ page }) {
    const tab = tabOf(page);
    const tree = await tab.session.send('Page.getFrameTree');
    tab.document = tree.frameTree.frame.loaderId;
    return { tree, startPage: !tab.started, loadFailure: tab.failure };
  },
  async asked({ page }) {
    const tab = tabOf(page);
    return { asked: tab.asked.list(tab.document) };
  },
  // A look begins: the frames of other origins are listed afresh.
  async look({ page }) {
    tabOf(page).frames = null;
    return {};
  },
  async frames({ page }) {
    return { frames: await listFrames(context, tabOf(page)) };
  },
  async frameScript({ page, frame, expression, awaitPromise }) {
    return { value: await evaluateIn(tabOf(page), frame, expression, awaitPromise) };
  },
  async tabs() {
    return { tabs: await tabs.list() };
  },
  async tab({ action }) {
    return tabs.act(action);
  },
  async cdp({ page, method, params }) {
    return { result: await tabOf(page).session.send(method, params ?? {}) };
  },
  async navigate({ url }) {
    await go(tabs.here(), url);
    return {};
  },
  async history({ delta }) {
    const { session } = tabs.here();
    const { currentIndex, entries } = await session.send('Page.getNavigationHistory');
    const entry = entries[currentIndex + delta];
    if (entry) await session.send('Page.navigateToHistoryEntry', { entryId: entry.id });
    return {};
  },
  async key({ chord }) {
    await tabs.here().page.keyboard.press(chord);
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
  async fixture({ method, url, status, body, contentType, delay }) {
    fixtures.push({ method: method || 'GET', url, status: status || 200, body: body || '', contentType: contentType || 'text/html; charset=utf-8', delay });
    return {};
  },
  async served() {
    return { served };
  },
  // A request of a session script with no page: answered from the fixtures alone in a test, and sent with the browser's own
  // cookies on the web.
  async sessionFetch({ url, method, headers, body }) {
    if (web) {
      const answer = await context.request.fetch(url, { method, headers: Object.fromEntries(headers || []), data: body || undefined, timeout: 30_000 });
      return { status: answer.status(), text: await answer.text(), cut: false };
    }
    served.push({ method, url, headers: Object.fromEntries((headers || []).map(([name, value]) => [name.toLowerCase(), value])), body: body || '' });
    const fixture = fixtureFor(method, url);
    if (!fixture) return { status: 404, text: `no fixture for ${method} ${url}`, cut: false };
    return { status: fixture.status, text: fixture.body, cut: false };
  },
  // A function of the harness's in a page of a site kept out of sight, in a world of its own, as the platforms run it.
  async sitePage({ origin, path, function: source, argument, timeoutMs }) {
    // One page for each address, as the platforms keep them: each account's own pages are a page of their own.
    let tab = sitePages.get(origin + path);
    if (!tab) {
      tab = await open();
      await go(tab, origin + path);
      await tab.page.waitForLoadState('load');
      sitePages.set(origin + path, tab);
    }
    const tree = await tab.session.send('Page.getFrameTree');
    const world = await tab.session.send('Page.createIsolatedWorld', { frameId: tree.frameTree.frame.id, worldName: 'Sid Skill' });
    const expression = `(${source})(${JSON.stringify(argument)})`;
    const result = await tab.session.send('Runtime.evaluate', { expression, contextId: world.executionContextId, awaitPromise: true, returnByValue: true, timeout: timeoutMs });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description || result.exceptionDetails.text);
    return { value: result.result.value ?? null };
  },
  async takeChooser() {
    const tab = tabs.here();
    const { chooser } = tab;
    tab.chooser = null;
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
    const reply = await Promise.race([
      commands[request.cmd](request),
      after(ANSWER_WAIT).then(() => { throw new Error('Chromium gave no answer in time.'); }),
    ]);
    process.stdout.write(`${JSON.stringify({ id: request.id, ok: true, ...reply })}\n`);
    if (request.cmd === 'close') break;
  } catch (error) {
    process.stdout.write(`${JSON.stringify({ id: request.id, ok: false, error: error.message })}\n`);
  }
}
process.exit(0);
