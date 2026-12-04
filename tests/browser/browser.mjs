// The hands and eyes for the tests: one Chromium page, driven by one JSON object per line.
// The harness decides what to do. This file only looks at the page and carries out the actions.

import readline from 'node:readline';
import { chromium } from 'playwright';

const browser = await chromium.launch({ channel: 'chrome', headless: true, chromiumSandbox: true });
const page = await browser.newPage({ viewport: { width: 800, height: 600 }, deviceScaleFactor: 1 });

const commands = {
  async open({ url }) {
    await page.goto(url, { waitUntil: 'load' });
    return {};
  },
  async observe() {
    let lastError;
    for (let attempt = 0; attempt < 10; attempt += 1) {
      try {
        await page.waitForLoadState('load', { timeout: 2000 });
        return { observation: await page.evaluate(readPage) };
      } catch (error) {
        lastError = error;
        await page.waitForTimeout(100);
      }
    }
    throw lastError;
  },
  async act({ actions }) {
    const results = [];
    for (const action of actions ?? []) {
      try {
        await perform(action);
        results.push({ id: action.id, ok: true });
      } catch (error) {
        results.push({ id: action.id, ok: false, error: error.message });
        break;
      }
    }
    return { results };
  },
  async close() {
    await browser.close();
    return {};
  },
};

function readPage() {
  const nodes = [];
  for (const element of document.querySelectorAll('h1, p, a, button, input')) {
    const box = element.getBoundingClientRect();
    if (box.width < 1 || box.height < 1) continue;
    const role = { H1: 'heading', P: 'text', A: 'link', BUTTON: 'button', INPUT: 'textbox' }[element.tagName];
    const label = element.labels?.[0]?.innerText ?? element.getAttribute('aria-label') ?? '';
    const name = (element.tagName === 'INPUT' ? label : element.innerText).trim().replace(/\s+/g, ' ');
    if (!name) continue;
    nodes.push({
      id: nodes.length + 1,
      role,
      name,
      x: box.x + window.scrollX,
      y: box.y + window.scrollY,
      w: box.width,
      h: box.height,
      value: element.value ?? '',
      kind: element.tagName === 'INPUT' ? element.type : '',
      depth: 1,
    });
  }
  return {
    screenshot: '',
    url: location.href,
    title: document.title,
    viewport: {
      width: window.innerWidth,
      height: window.innerHeight,
      scrollX: window.scrollX,
      scrollY: window.scrollY,
      pageWidth: document.documentElement.scrollWidth,
      pageHeight: document.documentElement.scrollHeight,
    },
    page: { nodes },
  };
}

async function perform(action) {
  if (action.kind === 'click') {
    await page.mouse.click(action.x, action.y);
  } else if (action.kind === 'type') {
    await page.keyboard.type(action.text ?? '');
  } else if (action.kind === 'key') {
    for (const key of (action.keys ?? '').split(/\s+/).filter(Boolean)) await page.keyboard.press(key);
  } else if (action.kind === 'navigate') {
    await page.goto(action.url, { waitUntil: 'load' });
  } else if (action.kind === 'wait') {
    await page.waitForTimeout(action.ms ?? 0);
  } else {
    throw new Error(`this small browser does not perform ${action.kind}`);
  }
}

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
