// What a page asks the network for that may change what it shows, as Sid's desktop keeps it (`automation/traffic.rs` in the app):
// its documents, scripts, style sheets and data, and the channels it keeps open.

const SHOWN = new Set(['Document', 'Stylesheet', 'Script', 'XHR', 'Fetch', 'EventSource']);
/// How long one that has come is still told of.
const KEPT = 10_000;

export class Asked {
  constructor(session, main) {
    this.all = new Map();
    const over = ({ requestId }) => {
      const one = this.all.get(requestId);
      if (one) one.ended ??= performance.now();
    };
    session.on('Network.requestWillBeSent', ({ requestId, type, frameId }) => {
      // A redirect goes on under the same number.
      if (!SHOWN.has(type) || this.all.has(requestId)) return;
      this.all.set(requestId, { began: performance.now(), leaves: type === 'Document' && frameId === main, stays: type === 'EventSource' });
    });
    // A document has come with its answer: the end of one that goes to a process of its own is told there.
    session.on('Network.responseReceived', ({ requestId, type }) => {
      if (type === 'Document') over({ requestId });
    });
    session.on('Network.loadingFinished', over);
    session.on('Network.loadingFailed', over);
    session.on('Network.webSocketCreated', ({ requestId }) => this.all.set(requestId, { began: performance.now(), leaves: false, stays: true }));
    session.on('Network.webSocketClosed', over);
  }

  /// Those of the last seconds and all that are still to come, each with how long ago it was asked for and came.
  list() {
    const now = performance.now();
    for (const [id, one] of this.all) if (now - one.ended > KEPT) this.all.delete(id);
    return [...this.all.values()].map(({ began, ended, leaves, stays }) => ({ began: now - began, ended: ended === undefined ? null : now - ended, leaves, stays }));
  }
}
