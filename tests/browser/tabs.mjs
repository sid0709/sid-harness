// The run's tabs in the test browser, as Sid's window keeps them (`sidebar/agent/tabs.rs` in the app): numbered as they
// open, each with the tab it was opened from. A page may open one too (a link to a new tab, `window.open`): it joins the
// list, and the run stays where it is until it goes there.

/// The words of a tab that closed under the run.
const GONE = 'That tab is no longer open.';

export class RunTabs {
  /// `open` makes a page of the browser's own, `attach` takes up one that a page opened, and `go` sends one to an address.
  constructor({ open, attach, go }) {
    this.make = { open, attach, go };
    this.entries = [];
    this.next = 1;
    this.current = null;
  }

  async start() {
    this.current = this.add(await this.make.open(), null);
    return this.current;
  }

  add(tab, from) {
    Object.assign(tab, { number: this.next, from });
    this.next += 1;
    this.entries.push(tab);
    tab.page.on('popup', async (page) => {
      try {
        const opened = await this.make.attach(page);
        opened.started = true;
        this.add(opened, tab.number);
      } catch {
        // It closed again before it could be looked at.
      }
    });
    tab.page.on('close', () => this.drop(tab));
    return tab;
  }

  /// Takes a tab out of the list; the run goes back to the tab it came from, else to the first.
  drop(tab) {
    this.entries = this.entries.filter((entry) => entry !== tab);
    if (this.current === tab) this.current = this.find(tab.from) ?? this.entries[0] ?? null;
  }

  find(number) {
    return this.entries.find((entry) => entry.number === number);
  }

  /// The tab the run is in.
  here() {
    if (!this.current) throw new Error(GONE);
    return this.current;
  }

  /// The tabs as the harness reads them (`observe::TabInfo`).
  async list() {
    const waiting = this.current?.from;
    return Promise.all(this.entries.map(async (tab) => ({
      number: tab.number,
      ...(tab.from ? { from: tab.from } : {}),
      title: await titleOf(tab.page),
      url: tab.page.url(),
      state: tab === this.current ? 'here' : tab.loading ? 'loading' : tab.number === waiting ? 'waiting' : 'left',
    })));
  }

  /// A tab action of the run's (`action::Kind`), and whether the run is in another tab after it.
  async act(action) {
    const before = this.current;
    if (action.kind === 'new_tab') {
      const tab = this.add(await this.make.open(), before?.number ?? null);
      await this.make.go(tab, action.url);
      if (!action.background) this.current = tab;
    } else if (action.kind === 'switch_tab') {
      const tab = this.find(action.tab);
      if (!tab) throw new Error(GONE);
      this.current = tab;
    } else {
      const tab = action.tab == null ? before : this.find(action.tab);
      if (!tab) throw new Error('That tab is no longer part of this run.');
      if (tab.number === 1) throw new Error('The original tab stays open: use a tab opened by this run for this action.');
      this.drop(tab);
      // A parked tab is left open, and is no longer the run's.
      if (action.kind === 'close_tab') await tab.page.close();
    }
    if (this.current !== before) await this.here().page.bringToFront();
    return { switched: this.current !== before };
  }
}

/// A page's title, or none when it does not answer at once (it is loading).
async function titleOf(page) {
  const late = new Promise((resolve) => { setTimeout(resolve, 500, ''); });
  return Promise.race([page.title().catch(() => ''), late]);
}
