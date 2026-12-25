// The page side of a script's page API (`act/repl/page_api.js` in the script, `browse/tab/eval_page` in the harness).
// A script finds controls as a person reads them (a role and a name, a label, text, a placeholder) or by CSS, in this
// document, its open shadow roots and its frames of the same origin; reads them; and has them focused, set or chosen.
// Clicks and typing are the platform's real input, which the harness sends at the points this answers. Each control
// found is kept by a number (`handle`) for the script that found it (`gen`), so an action needs no second search. A
// form the page would send while a script works is held (`eval_guard`): what sends goes out as its own click.
// `page.js` calls this as `evalPage(operation, args, kit)` for its operations that begin with `eval_`.
(operation, args, {tag, role, label, value, box, clean, active, veil, standsIn}) => {
    const state = globalThis.sidEval || (globalThis.sidEval = {gen: null, handles: [], guard: null});
    const norm = text => clean(text).toLowerCase();
    const fits = (have, want, exact) => exact ? norm(have) === norm(want) : norm(have).includes(norm(want));
    const view = el => el.ownerDocument?.defaultView || window;
    // Every element of a root, with those of its open shadow roots and of its frames of the same origin.
    const elements = (root, out = []) => {
        for (const el of root.querySelectorAll("*")) {
            out.push(el);
            if (el.shadowRoot) elements(el.shadowRoot, out);
            if (tag(el) === "iframe" || tag(el) === "frame") {
                let inner = null;
                try {
                    inner = el.contentDocument;
                } catch {
                    inner = null;
                }
                if (inner?.documentElement) elements(inner, out);
            }
        }
        return out;
    };
    const visible = el => {
        const rect = el.getBoundingClientRect?.();
        if (!rect || rect.width <= 0 || rect.height <= 0) return false;
        const style = view(el).getComputedStyle(el);
        return style.visibility !== "hidden" && style.display !== "none";
    };
    const control = el => ["input", "select", "textarea"].includes(tag(el)) && !(tag(el) === "input" && el.type === "hidden")
        || el.isContentEditable && !el.parentElement?.isContentEditable
        || ["textbox", "combobox", "checkbox", "radio", "switch", "searchbox", "spinbutton", "slider", "listbox"]
            .includes(el.getAttribute?.("role") || "");
    // Whether a click on it sends its form.
    const submits = el => tag(el) === "input" && ["submit", "image"].includes(el.type)
        || tag(el) === "button" && (el.getAttribute("type") || "submit").toLowerCase() === "submit" && !!el.form;
    const secret = el => veil.password(el);
    // What a control holds, as a script may know it: nothing of a private detail that was typed into it.
    const open = (el, text) => veil.hides(el) ? "[private]" : text;
    const checked = el => {
        if (tag(el) === "input" && ["checkbox", "radio"].includes(el.type)) return el.checked;
        const aria = el.getAttribute?.("aria-checked");
        return aria === null || aria === undefined ? undefined : aria === "true";
    };
    const describe = el => {
        const handle = state.handles.push(el) - 1;
        const b = box(el);
        const ticked = checked(el);
        return {
            handle, role: role(el), name: (el.isContentEditable && label(el) === clean(el.innerText) ? open(el, label(el)) : label(el)).slice(0, 200), tag: tag(el),
            type: secret(el) ? "password" : tag(el) === "input" ? el.type : "",
            value: secret(el) ? (el.value ? "[hidden]" : "") : open(el, value(el).slice(0, 500)),
            ...(ticked === undefined ? {} : {checked: ticked}),
            disabled: !!el.disabled || el.getAttribute("aria-disabled") === "true",
            required: !!el.required || el.getAttribute("aria-required") === "true",
            visible: visible(el), submits: submits(el),
            dropdown: tag(el) === "select" && !el.multiple && !(el.size > 1),
            ...(tag(el) === "select" ? {options: Array.from(el.options, item => clean(item.label || item.text)).slice(0, 60)} : {}),
            box: {x: b.x, y: b.y, w: b.w, h: b.h},
        };
    };
    const kept = () => {
        if (args?.gen !== state.gen) return null;
        const el = state.handles[args.handle];
        return el?.isConnected ? el : null;
    };
    const gone = {error: "The control is gone from the page: find it again."};

    if (operation === "eval_find") {
        if (args.gen !== state.gen) {
            state.gen = args.gen;
            state.handles = [];
        }
        let found;
        if (args.by === "css") {
            const roots = [document, ...elements(document).filter(el => el.shadowRoot).map(el => el.shadowRoot)];
            try {
                found = roots.flatMap(root => Array.from(root.querySelectorAll(args.css)));
            } catch {
                return {error: `${JSON.stringify(args.css)} is not a CSS selector.`};
            }
        } else {
            const want = args.by === "role" ? args.name : args.text;
            const named = el => {
                if (args.by === "role") return role(el) === args.role && (!want || fits(label(el), want, args.exact));
                if (args.by === "label") return control(el) && fits(label(el), want, args.exact);
                if (args.by === "placeholder") return fits(el.getAttribute?.("placeholder") || "", want, args.exact);
                // Text: the innermost element whose words hold it.
                return fits(el.innerText || "", want, args.exact)
                    && !Array.from(el.children).some(child => fits(child.innerText || "", want, args.exact));
            };
            found = elements(document).filter(named);
            if (args.by === "text") found = found.filter(visible);
            // Exact names first, then the rest in the page's order.
            if (!args.exact && want) {
                const exact = el => norm(args.by === "placeholder" ? el.getAttribute("placeholder") : label(el)) === norm(want);
                found = [...found.filter(exact), ...found.filter(el => !exact(el))];
            }
        }
        return {matches: found.slice(0, 20).map(describe), count: found.length};
    }
    if (operation === "eval_point") {
        // Where to click it, in the viewport's pixels, once it is scrolled into view; and whether something else is
        // drawn there over it (a label of its own is not, nor what stands in for it, `page_press.js`).
        const el = kept();
        if (!el) return gone;
        el.scrollIntoView?.({block: "center", inline: "nearest", behavior: "instant"});
        const b = box(el);
        const left = Math.max(0, b.x), top = Math.max(0, b.y);
        const right = Math.min(innerWidth, b.x + b.w), bottom = Math.min(innerHeight, b.y + b.h);
        if (right <= left || bottom <= top) return {error: "The control is not on the screen."};
        const x = (left + right) / 2, y = (top + bottom) / 2;
        let hit = document.elementFromPoint(x, y); // sid:top what covers a control in a frame is not judged (`inFrame`)
        while (hit?.shadowRoot?.elementFromPoint?.(x, y) && hit.shadowRoot.elementFromPoint(x, y) !== hit) {
            hit = hit.shadowRoot.elementFromPoint(x, y);
        }
        const own = node => node === el || el.contains?.(node) || Array.from(el.labels || []).some(item => item.contains(node));
        const inFrame = el.ownerDocument !== document;
        return {x, y, covered: !inFrame && !!hit && !own(hit) && !standsIn(hit, el)};
    }
    if (operation === "eval_focus") {
        // The keyboard to it, with what it holds selected, so typing replaces it.
        const el = kept();
        if (!el) return gone;
        el.focus?.({preventScroll: true});
        try {
            el.select?.();
        } catch {
            // Some fields have no selection.
        }
        if (el.isContentEditable) view(el).getSelection()?.selectAllChildren(el);
        if (tag(el) === "input" && el.value && el.selectionStart === null) {
            // Email and number fields have no selection: they are emptied so the typing replaces what they held.
            const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value")?.set;
            if (setter) setter.call(el, "");
            el.dispatchEvent(new (view(el).Event)("input", {bubbles: true}));
        }
        const now = active();
        return {focused: now === el || !!el.contains?.(now)};
    }
    if (operation === "eval_state") {
        const el = kept();
        if (!el) return gone;
        const ticked = checked(el);
        return {
            value: secret(el) ? "" : open(el, tag(el) === "select" ? value(el) : String(el.isContentEditable ? el.innerText : el.value ?? "")),
            length: String(el.value ?? "").length, ...(ticked === undefined ? {} : {checked: ticked}),
        };
    }
    if (operation === "eval_set") {
        // Sets a field as the page's own setter takes a person's typing, and says so with `input` and `change`.
        const el = kept();
        if (!el) return gone;
        const text = String(args.text ?? "");
        el.focus?.({preventScroll: true});
        if (el.isContentEditable) {
            el.textContent = text;
        } else {
            const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value")?.set;
            if (setter) setter.call(el, text);
            else el.value = text;
        }
        veil.own(el, text);
        for (const type of ["input", "change"]) el.dispatchEvent(new (view(el).Event)(type, {bubbles: true}));
        return {set: true};
    }
    if (operation === "eval_select") {
        // Chooses an option of a native dropdown by its words or its value, with no list opened.
        const el = kept();
        if (!el) return gone;
        if (tag(el) !== "select") return {error: "It is not a native dropdown: click it and pick the option on the page."};
        const options = Array.from(el.options);
        const words = item => item.label || item.text;
        const option = options.find(item => norm(words(item)) === norm(args.option) || norm(item.value) === norm(args.option))
            || options.find(item => norm(words(item)).startsWith(norm(args.option)));
        if (!option) {
            return {error: `The dropdown has no option ${JSON.stringify(args.option)}.`, options: options.map(item => clean(words(item))).slice(0, 60)};
        }
        if (option.disabled) return {error: `The option ${JSON.stringify(clean(words(option)))} is disabled.`};
        el.focus?.({preventScroll: true});
        const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value")?.set;
        if (setter) setter.call(el, option.value);
        else el.value = option.value;
        for (const type of ["input", "change"]) el.dispatchEvent(new (view(el).Event)(type, {bubbles: true}));
        return {chosen: clean(words(option)), taken: el.value === option.value};
    }
    if (operation === "eval_read") {
        const el = kept();
        if (!el) return gone;
        return {text: secret(el) ? "" : open(el, clean(el.innerText || el.textContent || "", 20000))};
    }
    if (operation === "eval_click") {
        // A click by script, where the platform cannot click at a point of this frame.
        const el = kept();
        if (!el) return gone;
        el.click?.();
        return {clicked: true};
    }
    if (operation === "eval_text") {
        // Whether the page shows these words now.
        return {found: elements(document).some(el => !el.children.length && visible(el) && fits(el.textContent || "", args.text, false))
            || fits(document.body?.innerText || "", args.text, false)};
    }
    if (operation === "eval_controls") {
        return {controls: elements(document).filter(el => control(el) || tag(el) === "button" || submits(el))
            .filter(visible).slice(0, 80).map(describe), gen: state.gen};
    }
    if (operation === "eval_guard") {
        // While a script works, a form the page would send is held, and counted.
        if (!state.guard) {
            state.guard = {on: false, held: 0};
            document.addEventListener("submit", event => {
                if (!state.guard.on) return;
                event.preventDefault();
                event.stopImmediatePropagation();
                state.guard.held += 1;
            }, true);
        }
        if (args.on && !state.guard.on) state.guard.held = 0;
        state.guard.on = !!args.on;
        return {held: state.guard.held};
    }
    if (operation === "eval_view") return {url: location.href, w: innerWidth, h: innerHeight};
    if (operation === "eval_frames") {
        // The frames of this document, where each one's document is drawn, in the viewport's pixels.
        return {frames: Array.from(document.querySelectorAll("iframe, frame")).map(el => { // sid:top a frame answers for its own
            const b = box(el);
            return {src: el.src || "", name: el.name || "", x: b.x + el.clientLeft, y: b.y + el.clientTop,
                w: el.clientWidth, h: el.clientHeight};
        })};
    }
    return {error: `No page operation ${operation}.`};
}
