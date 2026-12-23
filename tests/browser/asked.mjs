// What a page asks the network for that may change what it shows, as Sid's desktop keeps it (`automation/asked.rs` in the app): its
// documents, scripts, style sheets and data, and the channels it keeps open.

const SHOWN = new Set(['Document', 'Stylesheet', 'Script', 'XHR', 'Fetch', 'EventSource']);
// How long one that has come is still told of.
const KEPT = 10_000;

export class Asked {
  constructor(session, main) {
    this.main = main;
    this.all = new Map();
    const now = () => performance.now();
    const over = ({ requestId }) => {
      const one = this.all.get(requestId);
      if (one) one.ended ??= now();
    };
    session.on('Network.requestWillBeSent', ({ requestId, type, frameId, loaderId }) => {
      // A redirect goes on under the same id.
      if (!SHOWN.has(type) || this.all.has(requestId)) return;
      this.all.set(requestId, { began: now(), of: loaderId, documentOf: type === 'Document' && frameId, stays: type === 'EventSource' });
    });
    // A document has come with its answer: the end of one that goes to a process of its own is told there.
    session.on('Network.responseReceived', ({ requestId, type }) => {
      if (type === 'Document') over({ requestId });
    });
    session.on('Network.loadingFinished', over);
    session.on('Network.loadingFailed', over);
    session.on('Network.webSocketCreated', ({ requestId }) => this.all.set(requestId, { began: now(), of: '', documentOf: false, stays: true }));
    session.on('Network.webSocketClosed', over);
  }

  // Those of the last seconds and all that are still to come, each with how long ago it was asked for and came, for a page that shows
  // `document`: its loader, which is also the id of the request for it.
  list(document) {
    const now = performance.now();
    if (this.shown !== document) {
      // What the documents before this one asked for is nobody's now, and its end may never be told.
      const came = this.all.get(document)?.ended;
      for (const [id, one] of this.all) if (one.of !== document && !(one.began >= came)) this.all.delete(id);
      this.shown = document;
    }
    for (const [id, one] of this.all) if (now - one.ended > KEPT) this.all.delete(id);
    return [...this.all.values()].map(({ began, ended, documentOf, stays }) => (
      { began: now - began, ended: ended === undefined ? null : now - ended, leaves: documentOf === this.main, stays }));
  }
}
