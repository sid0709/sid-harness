// Whether the page has come to rest (`browse/rest.rs`): when it last changed, noted from one look to the next, and the wait until
// nothing more comes. `page.js` calls this as `resting()`, and with it `watch(root)` on every part of the page that a look walks
// through, and `rest(args)` for its `rest` operation.
//
// The harness knows what the browser is still fetching for the page; what the page itself says is here. It is at rest when its
// document has come whole, nothing of it changed for `still` milliseconds, and no part of it is on its way in or out (a dialog that
// fades, a section that unfolds). What goes on by itself for ever is no news of the page and keeps nobody waiting: what a script
// writes on the same element again and again (an animation, a clock, a counter), an attribute written with the value it had, an
// animation without end, and what moves inside a control that was pressed. Sid's own cursor is no part of the page.
() => {
    const now = () => performance.now();
    const AGAIN = 200, ON_ITS_WAY = 600, ALONE = 1000, KEPT = 1000;
    const CONTROLS = "a, button, label, input, select, textarea, summary, [role=button], [role=link], [role=tab], [role=checkbox], [role=switch], [role=radio], [role=option], [role^=menuitem]";
    // A field that says it gives suggestions to what is typed into it: they come a moment after the last letter.
    const SUGGESTS = "[role=combobox], [role=searchbox], [type=search], [aria-autocomplete=list], [aria-autocomplete=both], [aria-haspopup=listbox], [role=combobox] *";
    // The properties that show or hide a part of the page, or move it: a colour that fades changes nothing a look reads.
    const MOVES = /^(opacity|visibility|display|transform|translate|scale|rotate|clip-?path|content-?visibility|((min|max)-?)?(width|height|(block|inline)-?size)|top|left|right|bottom|(inset|margin|padding|flex|grid-?template).*)$/i;
    // `news`: when the page changed, the latest last.
    const state = globalThis.sidRest ||= {news: [now()], seen: new WeakMap(), roots: new Map()};
    const quiet = () => now() - state.news.at(-1);

    // Whether the same was written on this element a moment ago.
    const again = (node, what, at) => {
        let seen = state.seen.get(node);
        if (!seen) state.seen.set(node, seen = new Map());
        const last = seen.get(what);
        seen.set(what, at);
        return at - last < AGAIN;
    };
    const news = ({type, target, attributeName, oldValue, addedNodes, removedNodes}, at) => {
        if (target === globalThis.sidCursor) return false;
        if (type === "attributes") return target.getAttribute(attributeName) !== oldValue && !again(target, attributeName, at);
        if (type === "characterData") return target.data !== oldValue && !again(target.parentNode || target, "#text", at);
        const nodes = [...addedNodes, ...removedNodes].filter(node => node !== globalThis.sidCursor && node.nodeType !== Node.COMMENT_NODE);
        return nodes.some(node => node.nodeType !== Node.TEXT_NODE) || nodes.length > 0 && !again(target, "#text", at);
    };
    const watch = root => {
        // A part that left the page is let go: a frame that went to another document, a control that was drawn anew.
        for (const [old, observer] of root === document ? state.roots : []) {
            if (old.host ? old.host.isConnected : old.defaultView) continue;
            observer.disconnect();
            state.roots.delete(old);
        }
        if (state.roots.has(root)) return;
        const observer = new MutationObserver(changes => {
            const at = now();
            // Every one is noted, for what comes again is known by the one before.
            if (changes.filter(change => news(change, at)).length) state.news.push(at);
            if (state.news.length > 2 * KEPT) state.news.splice(0, KEPT);
        });
        observer.observe(root, {subtree: true, childList: true, attributes: true, attributeOldValue: true, characterData: true, characterDataOldValue: true});
        state.roots.set(root, observer);
    };

    // How long the parts of the page that are on their way still take.
    const moving = () => {
        let left = 0;
        for (const root of state.roots.keys()) {
            for (const animation of root.getAnimations()) {
                const {effect, playState, currentTime, playbackRate, transitionProperty} = animation;
                const target = effect?.target;
                if (playState !== "running" || !target?.isConnected || target === globalThis.sidCursor || target.closest(CONTROLS)) continue;
                const takes = (effect.getComputedTiming().endTime - currentTime) / Math.abs(playbackRate || 1);
                if (!(takes > left && takes <= ON_ITS_WAY)) continue;
                const properties = transitionProperty ? [transitionProperty] : effect.getKeyframes().flatMap(Object.keys);
                if (properties.some(name => MOVES.test(name))) left = takes;
            }
        }
        return left;
    };
    // Whether the page never stood still from `from` to `to` milliseconds ago, when nobody did anything to it: it will not now either.
    const restless = ([from, to], still) => {
        const at = now(), changes = state.news.filter(time => time > at - from && time < at - to);
        const pauses = [...changes, at - to].map((time, index) => time - (index ? changes[index - 1] : at - from));
        return from - to >= ALONE && Math.max(...pauses) < still;
    };
    const suggests = () => {
        let field = document.activeElement;
        for (let inner; (inner = field?.shadowRoot?.activeElement || field?.contentDocument?.activeElement);) field = inner;
        return Boolean(field?.matches(SUGGESTS));
    };

    // Waits until the page is at rest, no sooner than `least` milliseconds from now (`typed`, in a field that gives suggestions) and no
    // longer than `most`, and says how long nothing of it has changed. A document that has not come whole is waited for in the first
    // `load` of them: its text may be there long before its last picture. A page that is `restless` is not waited for to be still.
    const rest = ({still, least = 0, typed = 0, most, load = 0, alone}) => new Promise(done => {
        watch(document);
        const began = now(), ever = Boolean(alone) && restless(alone, still);
        const first = typed > least && suggests() ? typed : least;
        const look = () => {
            const spent = now() - began;
            const loading = document.readyState === "loading" || document.readyState !== "complete" && spent < load;
            const left = Math.max(first - spent, ever ? 0 : still - quiet(), loading ? 20 : 0, moving());
            if (left > 0 && spent < most) return void setTimeout(look, Math.min(left, most - spent));
            done({still: left <= 0, restless: ever, loading: document.readyState !== "complete", quiet: Math.round(quiet())});
        };
        look();
    });

    return {watch, rest};
}
