// An option chosen by its words, in whatever holds options: a native list, a group of boxes, a list the page draws when its
// control is pressed. `page.js` hands it to `page_fill.js`, which calls it as `choose(el, wanted, also, page)`, and asks with
// `stands(el, result)` whether the control still shows what was chosen.
//
// The words are the option's own, whole and in any case, or "Category > Item" for a list in groups, or one whose rows open others.
// Words that an option holds, or that begin with an option's, are taken for it where one option alone fits them and all of the list was
// seen, and what was chosen is told. Answers `{holds, was, picked, shown, offers, unsure}`, with `near` when the option's words are not the ones asked
// for, or `{why}`: with `late` where the list has no options yet, with `other` where it has others. The box of a group that the words
// name is the caller's to set (`inGroup`).
({active, clean, editable, enter, fire, label, leave, press, tag}) => {
    const ITEMS = "[role=option], [role=menuitemradio], [role=menuitemcheckbox], [role=menuitem], [role=treeitem]";
    const BOXES = `input[type=radio], input[type=checkbox], [role=radio], [role=checkbox], ${ITEMS}, button, [role=button]`;
    const now = () => performance.now();
    const words = text => clean(text).toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();
    const says = (text, wanted) => clean(text).toLowerCase() === clean(wanted).toLowerCase() || !!words(wanted) && ` ${words(text)} `.includes(` ${words(wanted)} `);
    const nameOf = item => clean(item.getAttribute("aria-label") || item.innerText || item.textContent);
    const marked = item => ["aria-selected", "aria-checked"].some(state => item.getAttribute(state) === "true");
    const showing = item => {
        const b = item.getBoundingClientRect();
        return b.width > 0 && b.height > 0 && item.ownerDocument.defaultView.getComputedStyle(item).visibility === "visible";
    };

    // Which of these names the words mean, or -1. `codes` are what a native list sends for each ("CA" for "California").
    const meant = (names, wanted, {codes = [], loose = false} = {}) => {
        const plain = clean(wanted).toLowerCase(), asked = words(wanted);
        const exact = [[names, name => clean(name).toLowerCase() === plain], [names, name => !!asked && words(name) === asked], [codes, code => clean(code).toLowerCase() === plain]];
        // An option that holds the words is meant by them. One whose words only begin them may be another answer ("No" for "No
        // preference"), unless they are several, or a sign parts them from the rest ("No, never").
        const near = asked ? [
            [names, name => ` ${words(name)} `.includes(` ${asked} `)],
            [names, name => !!words(name) && ` ${asked} `.startsWith(` ${words(name)} `) && (words(name).includes(" ") || /^[\p{L}\p{N}]+\s*[^\p{L}\p{N}\s]/u.test(plain))],
        ] : [];
        for (const [list, fits] of loose ? [...exact, ...near] : exact) {
            const found = list.flatMap((one, at) => fits(one) ? [at] : []);
            if (found.length) return new Set(found.map(at => names[at])).size === 1 ? found[0] : -1;
        }
        return -1;
    };

    // The options a list has, the ones that share a word with what was asked for first, and how many more there are.
    const MOST = 12;
    const listed = (names, wanted) => {
        const asked = words(wanted).split(" ");
        const all = [...new Set(names.filter(Boolean))];
        const near = all.filter(name => words(name).split(" ").some(word => asked.includes(word)));
        const told = [...new Set([...near, ...all])].slice(0, MOST).map(name => JSON.stringify(name.slice(0, 60)));
        return told.join(", ") + (all.length > MOST ? ` and ${all.length - MOST} more` : "");
    };
    const none = (names, wanted) => names.some(Boolean)
        ? {why: `no option of it is ${JSON.stringify(wanted)}; it has ${listed(names, wanted)}`, other: true}
        : {why: "it offers no option yet", late: true};

    const inSelect = (el, wanted, also, anew) => {
        const options = Array.from(el.options).filter(option => !option.matches(":disabled"));
        const names = options.map(option => clean(option.label || option.text)), codes = options.map(option => option.value);
        const paths = options.map(({parentElement: group}, at) => tag(group) === "optgroup" ? `${group.label} > ${names[at]}` : "");
        const pick = one => {
            const at = meant(names, one, {codes, loose: true});
            return at < 0 ? meant(paths, one) : at;
        };
        const at = pick(wanted);
        // A list with a prompt and nothing else is one that waits for another answer.
        if (at < 0) return {...none(names, wanted), late: options.length < 2};
        const chosen = new Set((el.multiple ? [wanted, ...also] : [wanted]).map(one => options[pick(one)]).filter(Boolean));
        const was = !anew && Array.from(el.options).every(option => option.selected === chosen.has(option));
        // One that is to be chosen anew is let go of first: a page hears only of a change.
        for (const now of was ? [] : anew ? [new Set(), chosen] : [chosen]) {
            enter(el);
            for (const option of Array.from(el.options)) option.selected = now.has(option);
            fire(el, "input", "Event");
            fire(el, "change", "Event");
        }
        return {holds: true, was, picked: names[at], near: meant([names[at], paths[at]], wanted, {codes: [codes[at]]}) < 0};
    };

    // A group of boxes, or one box of several to pick from, which stands for all of them: given words, it is the box that says them.
    const ONE = "input[type=radio], [role=radio], [role=menuitemradio]";
    const isGroup = el => el.matches(ONE) || ["radiogroup", "group", "listbox"].includes(el.getAttribute("role")) && !!el.querySelector(BOXES);
    const boxesOf = el => {
        if (!el.matches(ONE)) return Array.from(el.querySelectorAll(BOXES));
        if (el.name) return Array.from(el.getRootNode().querySelectorAll("input[type=radio]")).filter(box => box.name === el.name && box.form === el.form);
        for (let part = el.parentElement; part; part = part.parentElement) {
            const boxes = part.querySelectorAll(ONE);
            if (boxes.length > 1) return Array.from(boxes);
        }
        return [el];
    };
    const inGroup = (el, wanted) => {
        const boxes = boxesOf(el);
        const names = boxes.map(item => label(item));
        const at = meant(names, wanted, {loose: true});
        return at < 0 ? none(names, wanted) : {box: boxes[at], picked: names[at], near: meant([names[at]], wanted) < 0};
    };

    // What a control says it holds, and what the page shows beside it (a chip, the choice drawn over an empty field): the words of
    // the smallest part of the page that has this control and no other.
    const own = el => clean(tag(el) === "input" ? el.value : el.innerText);
    const around = el => {
        const others = part => Array.from(part.querySelectorAll("input:not([type=hidden]), select, textarea, [role=combobox]"))
            .some(other => other !== el && !el.contains(other) && !other.contains(el));
        let part = el;
        while (part.parentElement && part.parentElement !== el.ownerDocument.body && !others(part.parentElement)) part = part.parentElement;
        return clean(part.innerText);
    };

    // A text by its length and a number made of it, for telling whether it is still the same.
    const trace = text => `${text.length}:${Array.from(text).reduce((sum, letter) => Math.imul(31, sum) + letter.codePointAt(0) | 0, 7)}`;

    // The parts of the page that come or are changed from now on, but for those that hold the control itself.
    const watch = el => {
        const fresh = new Set();
        const seen = new MutationObserver(changes => {
            for (const {type, target, addedNodes} of changes) {
                for (const part of type === "childList" ? addedNodes : [target]) {
                    if (part.nodeType === Node.ELEMENT_NODE && !part.contains(el)) fresh.add(part);
                }
            }
        });
        const what = {subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "hidden", "aria-hidden", "open", "data-state"]};
        for (const root of new Set([el.ownerDocument, el.getRootNode()])) seen.observe(root, what);
        return {fresh, stop: () => seen.disconnect()};
    };

    // The options the control offers now: those of the list it names, else of what its press brought, else of a list that was open.
    const offered = (el, fresh, open) => {
        const roots = [...new Set([el.getRootNode(), el.ownerDocument])];
        const inner = [el, ...el.querySelectorAll("input")];
        const ids = inner.flatMap(node => ["aria-controls", "aria-owns"].flatMap(name => (node.getAttribute(name) || "").split(/\s+/))).filter(Boolean);
        const lists = ids.map(id => roots.map(root => root.getElementById?.(id)).find(Boolean)).filter(Boolean);
        const real = items => [...new Set(items)].filter(item => item !== el && !item.contains(el) && item.getAttribute("aria-disabled") !== "true" && showing(item) && nameOf(item));
        const parts = [...fresh].filter(part => part.isConnected);
        const all = roots.flatMap(root => Array.from(root.querySelectorAll(ITEMS)));
        const ways = [
            () => lists.flatMap(list => Array.from(list.querySelectorAll(ITEMS))),
            () => all.filter(item => parts.some(part => part.contains(item))),
            () => open ? all.filter(item => item.closest("[role=listbox], [role=menu], [role=tree]")) : [],
            // A list with no roles: the innermost elements of what came that have words of their own.
            () => [...lists, ...parts].flatMap(part => [part, ...part.querySelectorAll("li, a, button, div, span, td")])
                .filter(item => !Array.from(item.children).some(child => nameOf(child)) || tag(item) === "li"),
        ];
        for (const way of ways) {
            const items = real(way());
            if (items.length) return items;
        }
        return [];
    };

    const drawn = async (el, wanted, page) => {
        if (!page.anew && own(el) && meant([own(el)], wanted) === 0) return {holds: true, was: true, picked: own(el)};
        const before = around(el);
        const open = el.getAttribute("aria-expanded") === "true";
        const {fresh, stop} = watch(el);
        // The rows of the levels a choice went down are no options of the next.
        const passed = new Map();
        const all = () => offered(el, fresh, open), look = () => all().filter(item => passed.get(item) !== nameOf(item));
        const until = async (done, most) => {
            for (const start = now(); !done() && now() - start < most && !page.over();) await page.wait(25);
            return done();
        };
        // The list is closed as a person closes one: they go elsewhere, press Escape, or press the control again. Only a list that is
        // open is: an Escape with none open closes the window the form is in.
        const opened = () => all().length > 0 || el.isConnected && el.getAttribute("aria-expanded") === "true";
        const escape = () => ["keydown", "keyup"].forEach(type => fire(active() || el, type, "KeyboardEvent", {key: "Escape", code: "Escape", keyCode: 27}));
        const close = async () => {
            for (const way of [leave, escape, () => press(el)]) {
                if (await until(() => !opened(), way === leave ? 40 : 150)) return;
                way();
            }
            await page.quiet(20, 120);
        };
        const take = async (item, asked = wanted) => {
            const picked = nameOf(item);
            // Some lists mark the option the keyboard stands at as they mark a chosen one: of a list that takes one, the control says which it is.
            const marks = marked(item);
            const several = !!item.closest("[aria-multiselectable=true]");
            const was = marks && (several || !page.anew && says(before, picked));
            const took = () => meant([own(el)], picked) === 0 || !marks && item.isConnected && marked(item)
                || !all().length && around(el) !== before && says(around(el), picked);
            if (!was) {
                item.scrollIntoView({block: "nearest", inline: "nearest", behavior: "instant"});
                press(item);
                await until(took, 700);
            }
            await close();
            const sure = was || await until(took, 300);
            return {holds: true, was, picked, shown: trace(around(el)), near: meant([picked], asked) < 0, unsure: !sure};
        };
        try {
            if (!open) press(el);
            const typable = () => [el, ...el.querySelectorAll("input"), active()].find(node => node && tag(node) === "input" && editable(node)
                && (node === el || el.contains(node) || [...fresh].some(part => part.contains(node))));
            await until(() => look().length > 0, typable() ? 500 : 1500);
            await page.quiet(40, 300);
            let items = look();
            const seen = items.map(nameOf);
            let at = meant(seen, wanted);
            if (at >= 0) return await take(items[at]);

            // The rest of a long list comes as it is scrolled.
            const walk = async name => {
                items = look();
                const at = meant(items.map(nameOf), name), pane = items[0] && scrolls(items[0]);
                if (at >= 0 || !pane) return at;
                pane.scrollTop = 0;
                while (!page.over()) {
                    await page.wait(20);
                    items = look();
                    seen.push(...items.map(nameOf));
                    const at = meant(items.map(nameOf), name);
                    if (at >= 0) return at;
                    if (pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 2) return -1;
                    pane.scrollTop += pane.clientHeight * .8;
                }
                return -1;
            };
            const levels = wanted.split(/\s>\s/).filter(level => words(level));
            if (levels.length > 1 && await walk(levels[0]) >= 0) return await down(levels, {walk, look, take, close, passed, until, page});
            const field = typable();
            if (field) return await byTyping(el, field, wanted, {look, take, close, seen, page, before});

            at = await walk(wanted);
            if (at < 0) {
                const near = meant([...new Set(seen)], wanted, {loose: true});
                if (near >= 0) at = await walk([...new Set(seen)][near]);
            }
            if (at >= 0) return await take(look()[at]);
            await close();
            return says(around(el), wanted) && around(el) !== own(el) ? {holds: true, was: true, picked: wanted} : none(seen, wanted);
        } finally {
            stop();
        }
    };

    const scrolls = item => {
        for (let part = item.parentElement; part && part !== item.ownerDocument.body; part = part.parentElement) {
            if (part.scrollHeight > part.clientHeight + 4 && /auto|scroll/.test(part.ownerDocument.defaultView.getComputedStyle(part).overflowY)) return part;
        }
        return null;
    };

    // A list whose rows open others: each row is pressed, and the next is looked for in what that brings.
    const down = async (levels, {walk, look, take, close, passed, until, page}) => {
        for (const [depth, level] of levels.entries()) {
            const at = await walk(level), rows = look();
            if (at >= 0 && depth === levels.length - 1) return take(rows[at], level);
            if (at < 0) {
                await close();
                return none(rows.map(nameOf), level);
            }
            for (const row of rows) passed.set(row, nameOf(row));
            press(rows[at]);
            await until(() => look().length > 0, 2000);
            await page.quiet(40, 300);
        }
    };

    // A list that is searched by typing: the words are typed, and the option is taken from what comes. A field that keeps words of
    // the person's own (a place with suggestions) keeps them, and its suggestions are told.
    const byTyping = async (el, field, wanted, {look, take, close, seen, page, before}) => {
        const search = async typed => {
            const old = look().map(nameOf).join("\n");
            await page.typeIn(field, typed);
            for (const start = now(); ;) {
                await page.wait(30);
                const items = look(), names = items.map(nameOf);
                const at = meant(names, wanted);
                if (at >= 0) return items[at];
                const came = names.length > 0 && names.join("\n") !== old;
                if (now() - Math.max(start, page.changed()) > (came ? 350 : 1300) || now() - start > 3500 || page.over()) {
                    seen.unshift(...names);
                    const near = meant(names, wanted, {loose: true});
                    return near >= 0 ? items[near] : null;
                }
            }
        };
        let item = await search(wanted);
        if (item) return take(item);
        await close();
        leave();
        await page.quiet(60, 400);
        if (field === el && meant([own(el)], wanted) === 0) {
            return {holds: true, picked: wanted, shown: trace(around(el)), offers: listed(seen, wanted)};
        }
        // The field let go of the words: only an option of its list will do, and one word of it may bring it.
        const first = clean(wanted).split(" ")[0];
        if (first !== clean(wanted) && first.length > 2) {
            press(el);
            item = await search(first);
            if (item) return take(item);
        }
        await page.typeIn(field, "");
        await close();
        leave();
        return says(around(el), wanted) && before === around(el) ? {holds: true, was: true, picked: wanted, shown: trace(before)} : none(seen, wanted);
    };

    const choose = async (el, wanted, also, page) => tag(el) === "select" ? inSelect(el, wanted, also, page.anew) : drawn(el, wanted, page);
    const stands = (el, {picked, shown}) => tag(el) === "select"
        ? Array.from(el.selectedOptions).some(option => clean(option.label || option.text) === picked)
        : meant([own(el)], picked) === 0 || trace(around(el)) === shown || says(around(el), picked);
    return {choose, stands, isGroup, inGroup};
}
