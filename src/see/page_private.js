// What a page holds that no model is to read, told by code alone: its password boxes, also one whose letters the page shows, and the fields a
// private detail of the person's was typed into. `page.js` calls this as `privacy({tag, label, active})`. What it keeps in mind lives as long
// as the page's document, in the harness's own world of it, where the page's scripts do not see it. The harness takes the words of such a
// field out of what is told, and paints its box over in the pictures (`person/secrets/fields.rs`).
({tag, label, active}) => {
    // The types of a box whose letters show.
    const LETTERS = ["text", "search", "email", "tel", "url", "number"];
    const MOST = 40;
    // The password boxes, each with what it was when it was one; and what became of each field a private detail was typed into (`detail`).
    const state = globalThis.sidPrivate ||= {boxes: new Map(), details: new WeakMap()};
    const attribute = (el, name) => el.getAttribute(name) || "";
    const styled = el => el.ownerDocument?.defaultView?.getComputedStyle?.(el) || {};
    const held = el => String((el.isContentEditable ? el.innerText : el.value) ?? "").trim();
    const core = words => String(words ?? "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
    // Whether it shows dots: the browser's own password box, or one the page's style makes dots of.
    const dots = el => el.type === "password" || (styled(el).webkitTextSecurity || "none") !== "none";
    const names = (el, word) => tag(el) === "input" && attribute(el, "autocomplete").toLowerCase().split(/\s+/).includes(word);

    const note = el => {
        state.boxes.delete(el);
        state.boxes.set(el, {form: el.form, root: el.getRootNode(), name: attribute(el, "name"), id: el.id || "", label: label(el)});
        if (state.boxes.size > MOST) state.boxes.delete(state.boxes.keys().next().value);
    };
    // Whether two names are one field's: where its label said "Show" it says "Hide" now.
    const alike = (one, other) => {
        const most = Math.min(one.length, other.length);
        let start = 0, end = 0;
        while (start < most && one[start] === other[start]) start++;
        while (end < most - start && one.at(-1 - end) === other.at(-1 - end)) end++;
        return !most || (start + end) * 2 > most;
    };
    // Whether it is the field that was noted, and not one a page made of its box since, for something else.
    const same = (el, was) => attribute(el, "name") === was.name && (el.id || "") === was.id && alike(label(el), was.label);
    const hidden = el => {
        const {width, height, right} = el.getBoundingClientRect(), {visibility, opacity} = styled(el);
        return width < 2 || height < 2 || right + scrollX <= 0 || visibility !== "visible" || opacity === "0";
    };
    // Whether it shows the letters of a password box that is out of sight, or out of the page: the box a page has beside it for them, or the
    // one it drew in its place.
    const standsFor = (el, box, was) => box !== el && box.type === "password"
        && (was.form?.isConnected ? el.form === was.form : el.getRootNode() === was.root)
        && (el.value !== "" && el.value === box.value || !!(was.name || was.id) && same(el, was)) && hidden(box);

    const password = el => {
        if (!el || tag(el) !== "input") return false;
        const was = state.boxes.get(el);
        const is = dots(el) || LETTERS.includes(el.type) && (names(el, "current-password") || !!was && same(el, was)
            || Array.from(state.boxes).some(([box, was]) => standsFor(el, box, was)));
        if (is) note(el);
        return is;
    };
    // The password boxes of a document or a shadow root, also those that do not show.
    const mind = root => {
        for (const el of root.querySelectorAll("input[type=password]")) note(el);
    };

    // What became of a field a private detail was typed into: true while it may show it, false once it does not, because the page emptied
    // it or it holds just the words the run typed there as its own since. Undefined for any other field, and until the detail is there.
    const detail = el => {
        const mark = state.details.get(el);
        if (!mark) return undefined;
        const words = held(el);
        if (!words && !mark.shown) return undefined;
        mark.shown = true;
        mark.over ||= !words;
        return !mark.over && core(words) !== mark.own;
    };
    // The run types these words of its own into it.
    const own = (el, words) => {
        const mark = state.details.get(el);
        if (mark) mark.own = core(words);
    };
    // Whether it shows something private in letters.
    const hides = el => (detail(el) || password(el)) && held(el) !== "" && !(tag(el) === "input" && dots(el));
    return {
        dots,
        password,
        mind,
        // The same for the whole page.
        mindAll: function all(root = document) {
            mind(root);
            for (const el of root.querySelectorAll("*")) {
                const inner = el.shadowRoot || tag(el) === "iframe" && el.contentDocument;
                if (inner) all(inner);
            }
            return true;
        },
        hides,
        // What the map says of it: `secret`, a field one signs in with, as the page itself marks it; and `veiled`, whether it shows something
        // private in letters, which is said to be over of a field that held a private detail.
        marks: el => {
            const veiled = hides(el) || (detail(el) === false ? false : undefined);
            return {...(password(el) || names(el, "one-time-code") ? {secret: true} : {}), ...(veiled === undefined ? {} : {veiled})};
        },
        own,
        // The field with the keyboard is about to take a private detail, or `words` of the run's own. Null when this document has none.
        typed: args => {
            const el = active();
            if (!el || tag(el) === "iframe" && !el.contentDocument) return null;
            if (args) own(el, args.words);
            else state.details.set(el, {own: null, shown: false, over: false});
            return true;
        },
    };
}
