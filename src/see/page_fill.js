// A form filled in one go (`browse/tab/act/fill.rs`): each control of a list is brought to hold what it was given, one after the
// other as a person goes through a form, with the page's own work done in between, and all of them are read back at the end.
// `page.js` calls this as `fillIn(args, kit)` for its `fill` operation; `page_choose.js` chooses in its lists.
//
// `entries` are `{id, role, name, kind, text, on, anew, done, more}`: the control by its number on the last look and what it was there
// (its role and name), and what it is to hold: `kind` is `type` or `choose` with `text`, `set` with `on`, or, for what the browser does
// itself and each alone, `enter` (the field gets the keyboard), `length` (how much it holds now) and `file` (whether the page shows that
// it has the file named `text`, and with `takes` what the control takes when it is another kind). A control that holds its value is left
// alone (`was`), but for one that is to be given it `anew`, or that the page marks as wrong. Answers with one result an entry, in their
// order: `{holds, was, picked, near, shown, shows, offers, unsure, marks}`, `{why}` (it does not hold it), or `{more, waited, lost}`: it
// is not at its end within `most` milliseconds, or before the person used the page. Then all of them are asked again, each that is at
// its end with its result as `done`, to be read back, and each of the others with its last result as `more`. With `back` and no
// entries, the field that was left last gets the keyboard again.
(args, kit) => {
    const {active, tag, role, label, box, clean, editable, refs, setValue, press, enter, leave, choose, stands, isGroup, inGroup, shownFor, veil} = kit;
    const {entries = [], most = 1500, patience = 2200, back} = args;
    if (back) return Promise.resolve(!active() && !!globalThis.sidLast?.isConnected && enter(globalThis.sidLast));
    const now = () => performance.now();
    const began = now();
    // A turn of the page's own work, and no more, for 0: a timer would wait longer than the page needs.
    const wait = ms => new Promise(done => {
        if (ms > 0) return void setTimeout(done, ms);
        const {port1, port2} = new MessageChannel();
        port1.onmessage = () => {
            port1.close();
            done();
        };
        port2.postMessage(0);
    });
    const until = async (done, ms) => {
        for (const start = now(); !done() && now() - start < ms;) await wait(20);
        return done();
    };

    // When the page last changed by itself or by what it was given. Sid's own cursor is no part of it.
    let changed = began;
    const sids = node => node === globalThis.sidCursor;
    const watcher = new MutationObserver(changes => {
        if (changes.some(({type, addedNodes, removedNodes}) => type !== "childList" || ![...addedNodes, ...removedNodes].every(sids))) changed = now();
    });
    const watched = {subtree: true, childList: true, attributes: true, characterData: true};
    const roots = new Set([document, ...refs.filter(node => node?.isConnected).map(node => node.getRootNode())]);
    for (const root of roots) watcher.observe(root, watched);
    // A press or a key of the person's own ends it at once: two would type into one form.
    let taken = false;
    const hands = ["pointerdown", "keydown"], person = event => { taken ||= event.isTrusted; };
    for (const root of roots) for (const type of hands) root.addEventListener(type, person, {capture: true, passive: true});
    const quiet = async (still, ms) => {
        for (const start = now(); now() - Math.max(start, changed) < still && now() - start < ms;) await wait(10);
    };

    // The control of an entry: the one the look numbered, or, where the page has drawn it anew since, the one in its place among
    // those of its role and name.
    const every = function* (root) {
        for (const el of root.querySelectorAll("*")) {
            yield el;
            if (el.shadowRoot) yield* every(el.shadowRoot);
            if (tag(el) === "iframe" && el.contentDocument) yield* every(el.contentDocument);
        }
    };
    const find = entry => {
        const old = refs[entry.id];
        const goesOn = name => !entry.name || name === entry.name || !!name && (name.startsWith(entry.name) || entry.name.startsWith(name));
        if (old?.isConnected && (!entry.role || role(old) === entry.role && goesOn(label(old)))) return old;
        const alike = Array.from(every(document)).filter(el => role(el) === entry.role && label(el) === entry.name && box(shownFor(el) || el).w > 0);
        const twins = (globalThis.sidMap || []).filter(node => node.role === entry.role && node.name === entry.name);
        const el = alike.length === twins.length ? alike[twins.findIndex(node => node.id === entry.id)] : alike.length === 1 ? alike[0] : null;
        if (el) refs[entry.id] = el;
        return el;
    };

    // A field takes its text as the browser's own editing gives it, so that the page hears of it what it hears of a person's typing.
    const typeIn = async (el, text) => {
        if (!enter(el)) return;
        const {ownerDocument: page} = el;
        if (el.isContentEditable) {
            page.getSelection().selectAllChildren(el);
            // An editor of the page's own reads the selection in its next turn.
            await wait(0);
        } else {
            el.select?.();
        }
        page.execCommand(text ? "insertText" : "delete", false, text);
    };

    const DATES = {date: "YYYY-MM-DD", month: "YYYY-MM", week: "YYYY-Www", time: "HH:MM", "datetime-local": "YYYY-MM-DDTHH:MM"};
    // A date as a date control keeps it, from the ways one is written; which of two numbers is the month is the page's language's to say.
    const dated = (el, text) => {
        const two = n => String(n).padStart(2, "0");
        const probe = value => {
            const field = el.ownerDocument.createElement("input");
            field.type = el.type;
            field.value = value;
            return field.value;
        };
        const written = text.trim(), clock = written.match(/^(\d{1,2})(?::(\d\d))?\s*([ap])\.?m\.?$/i);
        if (el.type === "time" && clock) return probe(`${two(clock[1] % 12 + (/p/i.test(clock[3]) ? 12 : 0))}:${clock[2] || "00"}`);
        const plain = probe(written.replace(/^(\d{4}-\d\d-\d\d) (?=\d)/, "$1T").replace(/^(?=\d:)/, "0"));
        if (plain || !["date", "month"].includes(el.type)) return plain;
        // The day is the one that is written, whatever zone the clock behind it is of.
        const stamp = written.match(/^(\d{4}-\d\d)(-\d\d)[T ]\d/);
        if (stamp) return probe(el.type === "month" ? stamp[1] : stamp[1] + stamp[2]);
        const yearFirst = written.match(/^(\d{4})[./-](\d{1,2})(?:[./-](\d{1,2}))?$/);
        const parts = written.match(/^(?:(\d{1,2})[./-])?(\d{1,2})[./-](\d{4})$/);
        let day, month, year;
        if (yearFirst) {
            [year, month, day] = [yearFirst[1], yearFirst[2], yearFirst[3] || 1];
        } else if (parts) {
            const [, first, second] = parts.map(Number);
            const monthFirst = second > 12 || first <= 12 && /^en(-us)?$/i.test(el.closest("[lang]")?.lang || navigator.language);
            [day, month, year] = [...(!parts[1] ? [1, second] : monthFirst ? [second, first] : [first, second]), parts[3]];
        } else {
            const read = new Date(text);
            if (!/\p{L}/u.test(text) || !/\d{4}/.test(text) || isNaN(read)) return "";
            [day, month, year] = [read.getDate(), read.getMonth() + 1, read.getFullYear()];
        }
        return probe(el.type === "month" ? `${year}-${two(month)}` : `${year}-${two(month)}-${two(day)}`);
    };
    // Whether a date is written without its day: a date control gets the first of the month then, which is told.
    const dayless = text => (text.match(/\d+/g) || []).length < (/\p{L}/u.test(text) ? 2 : 3);
    const digits = text => text.replace(/\D/g, "");
    // A number from the ways one is written: what stands between its thousands is no part of it, and a comma before what is less than
    // one is its point.
    const number = text => {
        const written = text.trim();
        if (!isNaN(written)) return /\d/.test(written) ? Number(written) : NaN;
        const [, whole, mark, point, part = ""] = written.match(/^([+-]?(?:\d{1,3}(?:([,. '’_\u00A0\u202F])\d{3})(?:\2\d{3})*|\d+))(?:([.,])(\d+))?$/) || [];
        return whole && mark !== point ? Number(`${whole.replace(/[^\d+-]/g, "")}.${part}`) : NaN;
    };
    const core = text => text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
    const PHONE = /^(?:\d+|[\d\s()+.-]{7,})$/;
    // Whether a sum has its cents: the same digits with the point elsewhere, or with none, are another sum.
    const cents = text => /^[^.]*\.\d{1,2}$|^[^,]*,\d{1,2}$/.test(text);
    const read = el => el.isContentEditable ? clean(el.innerText) : String(el.value ?? "");
    const has = (el, text) => {
        const value = read(el).trim();
        const asked = (el.isContentEditable ? clean(text) : text.replace(/\r\n?/g, "\n")).trim();
        if (value === asked) return true;
        if (["number", "range"].includes(el.type)) return value !== "" && Number(value) === number(asked);
        // A telephone number, or a sum, is the same one however its digits are set apart.
        return PHONE.test(asked) && core(value) === digits(asked) && cents(value) === cents(asked);
    };
    const typed = async (el, written, anew) => {
        const kind = tag(el) === "input" ? el.type : "";
        let text = written;
        if (text && DATES[kind]) {
            text = dated(el, text);
            if (!text) return {why: `it takes ${kind === "time" ? "a time" : "a date"} as ${DATES[kind]}`};
        }
        if (text && kind === "color" && !/^#[0-9a-f]{6}$/i.test(text)) return {why: "it takes a colour as #rrggbb"};
        if (text && ["number", "range"].includes(kind)) {
            if (isNaN(number(text))) return {why: "it takes a number"};
            text = String(isNaN(text) ? number(text) : text.trim());
        }
        const setter = !!DATES[kind] || ["color", "range"].includes(kind);
        if (has(el, text)) {
            if (!anew || !text || !setter && !editable(el)) return {holds: true, was: true};
            // A page hears of an answer it shows and does not know only when it changes: the field is emptied first.
            if (setter) setValue(el, "", 0, "deleteContentBackward");
            else await typeIn(el, "");
            await wait(0);
        }
        if (!setter && !editable(el)) return {why: "it cannot be typed into: a click may open what it is chosen in"};
        if (el.maxLength > 0 && text.length > el.maxLength) return {why: `it takes ${el.maxLength} characters at the most, and this has ${text.length}`};
        if (setter) {
            enter(el);
            setValue(el, text, text.length, "insertReplacementText", text);
        } else {
            await typeIn(el, text);
        }
        if (await until(() => has(el, text), el.isContentEditable ? 300 : 0)) return {holds: true};
        // A field whose page keeps its own idea of the value takes it by the value's own setter.
        if (!setter && !el.isContentEditable && !read(el)) setValue(el, text, text.length, "insertText", text);
        await wait(0);
        if (has(el, text)) return {holds: true};
        const value = read(el), short = PHONE.test(text) && digits(value).length > 6 && digits(text).endsWith(digits(value));
        // What a private detail left there is told to nobody.
        const told = most => veil.password(el) || veil.hides(el) ? "[private]" : value.slice(0, most);
        // More than was given, or a number without its country: whether that is right is for whoever gave it to see.
        if (short || core(text) && core(value).includes(core(text))) return {holds: true, shows: told(200)};
        return {why: value ? `it shows ${JSON.stringify(told(80))} instead` : text ? "it stayed empty" : "it was not emptied"};
    };

    // A box is brought to its state, not flipped: a click on one that is there already would leave it the other way.
    const state = el => tag(el) === "input" && ["checkbox", "radio"].includes(el.type) ? el.checked
        : ["aria-checked", "aria-pressed", "aria-selected"].map(name => el.getAttribute(name)).filter(value => value !== null).map(value => value === "true")[0];
    const setTo = async (el, on, there, anew) => {
        const is = () => state(there() || el);
        if (state(el) === undefined) return {why: "it is neither on nor off: a click on it is an action of its own"};
        if (state(el) === on) {
            if (!anew || role(el).endsWith("radio")) return {holds: true, was: true};
            press(el);
            await until(() => is() !== on, 500);
        }
        if (!on && role(el).endsWith("radio")) return {why: "one of its group stays chosen: choose another in its place"};
        for (const way of [() => tag(el) === "input" ? el.click() : press(el), () => press(el.labels?.[0] || el)]) {
            if (el.isConnected && state(el) !== on) way();
            if (await until(() => is() === on, 500)) return {holds: true};
        }
        return {why: `it stayed ${on ? "off" : "on"}`};
    };

    const searches = el => el.type === "search" || !!el.closest("[role=search], search");
    const lists = el => tag(el) === "select" || ["combobox", "listbox", "radiogroup", "radio", "menuitemradio"].includes(role(el)) && !editable(el);
    const page = {wait, quiet, typeIn, changed: () => changed, over: () => taken || now() - began > most + 3500};
    // Whether a file the control was given is there: the control has it, or the page says its name. A page's own words may hold a part
    // of the name ("Attach your letter", for letter.pdf): how often they do is asked for before the file is given, with no `said`.
    const hasFile = async entry => {
        const told = words => Array.from(roots).reduce((sum, root) => sum + clean((root.body || root).innerText ?? root.textContent).split(words).length - 1, 0);
        const bare = entry.text.replace(/(?<=.)\.[^.]*$/, "");
        if (entry.said === undefined) return {holds: true, said: told(bare)};
        const el = find(entry), control = [el, el?.control, el?.querySelector("input[type=file]")].find(node => node?.matches?.("input[type=file]"));
        const shows = () => Array.from(control?.files || []).some(file => file.name === entry.text) || told(entry.text) > 0 || told(bare) > entry.said;
        const kinds = (control?.accept || "").toLowerCase().split(",").map(kind => kind.trim()).filter(Boolean);
        const type = control?.files[0]?.type || "";
        const fits = kind => kind.startsWith(".") ? entry.text.toLowerCase().endsWith(kind) : !type || type === kind || type.startsWith(kind.replace("*", ""));
        return {holds: true, unsure: !await until(shows, 1500), ...(kinds.length && !kinds.some(fits) ? {takes: control.accept} : {})};
    };
    const one = async entry => {
        if (entry.kind === "file") return hasFile(entry);
        const el = find(entry);
        if (!el) return {why: "it is not on the page any more", late: true};
        if (el.matches(":disabled, [aria-disabled=true]")) return {why: "it is disabled", late: true};
        if (entry.kind === "enter") {
            if (!enter(el)) return {why: "it did not take the keyboard"};
            el.select?.();
            globalThis.sidLast = el;
            return {holds: true};
        }
        if (entry.kind === "length") return {holds: true, length: read(el).length};
        const anew = !!entry.anew || !!marked(entry);
        if (entry.kind === "set") return setTo(el, entry.on, () => find(entry), anew);
        // What a control named by its words alone turned out to be says how it takes its value.
        if (entry.kind === "type" && !lists(el) || editable(el) && searches(el)) {
            const result = await typed(el, entry.text, anew);
            if (result.holds) veil.own(el, result.shows === undefined ? read(el) : entry.text);
            return result.holds && el.type === "date" && entry.text && dayless(entry.text) ? {...result, shows: read(el)} : result;
        }
        if (isGroup(el)) {
            const {box: member, picked, near, ...none} = inGroup(el, entry.text);
            return member ? {...await setTo(member, true, () => inGroup(find(entry) || el, entry.text).box, anew), picked, near} : none;
        }
        return choose(el, entry.text, entries.filter(other => other !== entry && other.id === entry.id).map(other => other.text), {...page, anew});
    };
    const holds = (entry, result) => {
        const el = find(entry);
        if (!el) return false;
        if (entry.kind === "set") return state(el) === entry.on;
        if (result.picked !== undefined) return isGroup(el) ? state(inGroup(el, result.picked).box || el) !== false : stands(el, result);
        if (result.shows !== undefined) return result.shows === "[private]" || read(el).slice(0, 200) === result.shows;
        return has(el, tag(el) === "input" && DATES[el.type] ? dated(el, entry.text) : entry.text);
    };
    // What the page says against what a control now holds, in the words it ties to it.
    const marked = entry => {
        const el = find(entry);
        if (!el || el.getAttribute("aria-invalid") !== "true" && !el.matches(":user-invalid")) return "";
        const ids = ["aria-errormessage", "aria-describedby"].flatMap(name => (el.getAttribute(name) || "").split(/\s+/)).filter(Boolean);
        const said = ids.map(id => clean(el.getRootNode().getElementById?.(id)?.innerText)).filter(Boolean).join(" ");
        return (said || el.validationMessage || "it is not right").slice(0, 200);
    };

    const fill = async () => {
        const out = entries.map(entry => entry.done || {more: true});
        let queue = entries.map((entry, at) => ({entry, at, tries: 0})).filter(({entry}) => !entry.done);
        const spent = () => taken || now() - began > most;
        while (queue.length && !spent()) {
            const later = [];
            for (const item of queue) {
                // A control that was not ready is tried again when the page has changed since, and now and then.
                if (spent() || item.tries && changed < item.tried && now() - item.tried < 400) {
                    later.push(item);
                    continue;
                }
                const result = await one(item.entry);
                item.tried = now();
                item.first ??= item.tried - (item.entry.more?.waited || 0);
                item.tries++;
                // What the page has still to bring (the lists another answer fills) is waited for. A list that has its options, and not
                // this one, is looked at once or twice more, since it may still be the list for the answer before.
                const waits = item.tried - item.first < (result.late ? patience : 700) && (result.late || result.other && item.tries < 3);
                if (waits) later.push(item);
                out[item.at] = waits ? {more: true, waited: item.tried - item.first, why: result.why} : result;
                await wait(0);
            }
            queue = later;
            if (queue.length) await wait(40);
        }
        if (queue.length || ["enter", "length", "file"].includes(entries[0]?.kind)) return out;

        // The last field is left as every other was, and the page is given the time to say what it thinks of it. What it took back
        // meanwhile (a list drawn anew, a form filled in from a file) is given once more.
        leave();
        await quiet(60, 500);
        for (const [at, entry] of entries.entries()) {
            if (!out[at].holds || holds(entry, out[at])) continue;
            if (entry.more?.lost || spent()) {
                out[at] = entry.more?.lost ? {why: "the page did not keep it"} : {more: true, lost: true};
                continue;
            }
            const again = await one(entry);
            leave();
            await quiet(60, 300);
            out[at] = again.holds && holds(entry, again) ? {...again, was: false} : {why: again.why || "the page did not keep it"};
        }
        for (const [at, entry] of entries.entries()) {
            const said = out[at].holds && marked(entry);
            if (said) out[at].marks = said;
        }
        // The page is left where the form goes on, which the person sees and the next look starts from.
        const last = entries.length && find(entries.at(-1));
        if (last) {
            globalThis.sidLast = last;
            const b = box(shownFor(last) || last);
            if (b.y < 0 || b.y + b.h > innerHeight) (shownFor(last) || last).scrollIntoView({block: "center", behavior: "instant"});
        }
        return out;
    };
    return fill().finally(() => {
        watcher.disconnect();
        for (const root of roots) for (const type of hands) root.removeEventListener(type, person, {capture: true});
    });
}
