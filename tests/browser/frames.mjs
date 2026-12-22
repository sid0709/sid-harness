// The frames of other origins on a page, as Sid's desktop reads them (`browser/cef_page/frames.rs` in the app): the page
// script of the main frame cannot enter them. Chromium keeps one of the same site in the page's own process, where the
// page's DevTools session reaches it, and one of another site in a process of its own, with a session of its own.

/// The sessions of the frames in processes of their own, each kept while it answers.
const sessions = new WeakMap();

/// The frames of other origins of this look, listed the first time the harness asks for them.
export async function listFrames(context, tab) {
  if (!tab.frames) tab.frames = await found(context, tab);
  return tab.frames.map(({ id, url }) => ({ id, url }));
}

/// Runs an expression in the page script's world of a frame, made the first time this look asks for it.
export async function evaluateIn(tab, id, expression, awaitPromise) {
  const frame = tab.frames?.find((frame) => frame.id === id);
  if (!frame) throw new Error('That frame is no longer on the page.');
  if (!frame.world) {
    const world = await frame.session.send('Page.createIsolatedWorld', { frameId: frame.frame, worldName: 'Sid Agent Panel' });
    frame.world = world.executionContextId;
  }
  const answer = await frame.session.send('Runtime.evaluate', { contextId: frame.world, expression, returnByValue: true, silent: true, awaitPromise });
  return answer.result?.value ?? null;
}

async function found(context, tab) {
  const { frameTree } = await tab.session.send('Page.getFrameTree');
  const origin = frameTree.frame.securityOrigin;
  const list = [];
  const walk = (node) => {
    for (const child of node.childFrames ?? []) {
      const { id, url, securityOrigin } = child.frame;
      if (url.startsWith('http') && securityOrigin !== origin) list.push({ id, frame: id, url, session: tab.session });
      walk(child);
    }
  };
  walk(frameTree);
  const own = await Promise.all(tab.page.frames().slice(1).map((frame) => apart(context, frame)));
  return [...list, ...own.filter((frame) => frame?.url.startsWith('http'))];
}

/// A frame that Chromium keeps in a process of its own, with its session; none for one that is a part of the page's, or gone.
async function apart(context, frame) {
  for (const kept of [true, false]) {
    try {
      const session = kept ? sessions.get(frame) : await context.newCDPSession(frame);
      if (!session) continue;
      const { id, url } = (await session.send('Page.getFrameTree')).frameTree.frame;
      sessions.set(frame, session);
      return { id: `own-${id}`, frame: id, url, session };
    } catch {
      sessions.delete(frame);
    }
  }
  return null;
}
