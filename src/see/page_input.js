// Input with no real input (docs/agent-core.md H4.4 in the app): on a page that takes no input from outside (a phone's
// web view), the page script gives the page the events a person's pointer, keys and typing would, and the page's own
// handlers and the browser's default actions (a link followed, a form sent, a box ticked) answer them as they answer a
// person's. What only a person's hand can do, a drag or a file picker, is refused with why: the run gives it to the
// person. `page.js` calls this as `input(args, kit)` for its `input` operation; the harness puts the two together
// (`page::SCRIPT`). The input is the harness's `browse::Input`, in viewport pixels: a mouse event at a point, the wheel
// at a point, a key chord, or text for what has the focus. Answers `true`, or `{error}`.
(args, {active, tag, role, label, editable, secretField}) => {
    const view = el => el?.ownerDocument?.defaultView || window;
    // An event of the element's own window, which bubbles and may be cancelled; false when the page cancelled it.
    const fire = (el, type, kind, init = {}) => {
        const Kind = view(el)[kind] || globalThis[kind] || view(el).Event || globalThis.Event;
        return el.dispatchEvent(new Kind(type, {bubbles: true, cancelable: true, composed: true, ...init}));
    };
    const bits = modifiers => ({
        altKey: !!(modifiers & 1), ctrlKey: !!(modifiers & 2), metaKey: !!(modifiers & 4), shiftKey: !!(modifiers & 8),
    });
    // The element under a point of the viewport, through open shadow roots and the frames of the page's own origin, and
    // the point in its document.
    const at = (x, y) => {
        let el = document.elementFromPoint(x, y), dx = 0, dy = 0; // sid:top the way down starts there
        while (el) {
            const inner = el.shadowRoot?.elementFromPoint?.(x - dx, y - dy);
            if (inner && inner !== el) {
                el = inner;
                continue;
            }
            let frame = null;
            try {
                frame = tag(el) === "iframe" ? el.contentDocument : null;
            } catch {
                frame = null;
            }
            if (!frame) break;
            const rect = el.getBoundingClientRect();
            dx += rect.x + el.clientLeft;
            dy += rect.y + el.clientTop;
            const next = frame.elementFromPoint(x - dx, y - dy);
            if (!next) break;
            el = next;
        }
        return el ? {el, x: x - dx, y: y - dy} : null;
    };
    const field = el => ["input", "textarea"].includes(tag(el));
    // Sets a field's value as the page's own setter would take a person's typing, so a framework that watches the value
    // sees the change, and says so with `input` and `change`.
    const setValue = (el, next, caret, inputType, data = null) => {
        const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value")?.set;
        if (setter) setter.call(el, next);
        else el.value = next;
        try {
            el.setSelectionRange?.(caret, caret);
        } catch {
            // Email and number fields have no selection.
        }
        fire(el, "input", "InputEvent", {inputType, data});
        fire(el, "change", "Event");
        return true;
    };
    const selection = el => {
        try {
            return [el.selectionStart, el.selectionEnd];
        } catch {
            return [null, null];
        }
    };
    const insertText = (el, text) => {
        if (!el) return {error: "No editable field has focus."};
        if (!fire(el, "beforeinput", "InputEvent", {inputType: "insertText", data: text})) return true;
        if (el.isContentEditable) {
            if (!el.ownerDocument.execCommand?.("insertText", false, text)) {
                el.append(el.ownerDocument.createTextNode(text));
                fire(el, "input", "InputEvent", {inputType: "insertText", data: text});
            }
            return true;
        }
        if (!field(el)) return {error: "No editable field has focus."};
        const before = String(el.value ?? "");
        const [start, end] = selection(el);
        if (start == null) return setValue(el, before + text, before.length + text.length, "insertText", text);
        return setValue(el, before.slice(0, start) + text + before.slice(end ?? start), start + text.length, "insertText", text);
    };
    const erase = (el, backward) => {
        if (el.isContentEditable) {
            el.ownerDocument.execCommand?.(backward ? "delete" : "forwardDelete");
            return true;
        }
        const before = String(el.value ?? "");
        let [start, end] = selection(el);
        if (start == null) [start, end] = [before.length, before.length];
        if (start !== end) return setValue(el, before.slice(0, start) + before.slice(end), start, "deleteContentBackward");
        if (backward && start > 0) return setValue(el, before.slice(0, start - 1) + before.slice(start), start - 1, "deleteContentBackward");
        if (!backward && start < before.length) return setValue(el, before.slice(0, start) + before.slice(start + 1), start, "deleteContentForward");
        return true;
    };
    // Tab and Shift+Tab: the next or the last control a person's Tab would reach.
    const moveFocus = (el, step) => {
        const order = Array.from((el.ownerDocument || document).querySelectorAll(
            "a[href], button, input, select, textarea, summary, [tabindex], [contenteditable=''], [contenteditable=true]",
        )).filter(node => node.tabIndex >= 0 && !node.disabled && node.getClientRects().length > 0);
        if (!order.length) return true;
        const here = order.indexOf(el);
        order[(here + step + order.length) % order.length].focus();
        return true;
    };
    // What a key does once the page let it: types, sends the form, moves the focus, erases.
    const keyAction = (el, key, mods, printable) => {
        if (!el) return true;
        const typed = field(el) || el.isContentEditable;
        if (printable) {
            if (typed) return insertText(el, key);
            if (key === " " && (["button", "summary"].includes(tag(el)) || ["checkbox", "radio"].includes(el.type))) el.click();
            return true;
        }
        if (key === "Enter") {
            if (tag(el) === "textarea") return insertText(el, "\n");
            if (el.isContentEditable) {
                el.ownerDocument.execCommand?.("insertParagraph");
                return true;
            }
            if (tag(el) === "input" && el.form) {
                if (el.form.requestSubmit) el.form.requestSubmit();
                else el.form.submit();
                return true;
            }
            if (["a", "button", "summary"].includes(tag(el)) || ["button", "link"].includes(role(el))) el.click();
            return true;
        }
        if (key === "Tab") return moveFocus(el, mods.shiftKey ? -1 : 1);
        if ((key === "Backspace" || key === "Delete") && typed) return erase(el, key === "Backspace");
        if (key.toLowerCase() === "a" && (mods.ctrlKey || mods.metaKey) && typed) {
            if (el.select) el.select();
            else view(el).getSelection()?.selectAllChildren(el);
        }
        return true;
    };

    // Recover only a lost focus after a real click. Never redirect an existing selection,
    // click a second time, change a value, or focus a field behind an overlay.
    // Explicitly targeted typing may move from the preceding field to an
    // empty one. Lost-focus recovery is stricter and never moves a selection.
    if (args.type === "refocus" || args.type === "focusField") {
        const direct = args.type === "focusField";
        const el = globalThis.sidNodes?.[args.id];
        if (!el?.isConnected || !field(el) || !(editable(el) || secretField(el))
            || role(el) !== args.role || !args.name || label(el) !== args.name
            || el.matches(":disabled,[aria-disabled=true],[aria-readonly=true]") || (direct ? el.value !== "" : !!active())) return false;
        if (at(args.x, args.y)?.el !== el) return false;
        el.focus({preventScroll: true});
        return active() === el && (!direct || el.value === "");
    }
    // Text is about to go into the field `id`, which has the keyboard (`browse/tab/act/form.rs`). What the run typed there before is
    // selected, so the text replaces it, as it does for a person who types an answer again; `select` is false when the plan placed the
    // caret itself. What the page put there (a country's code, the start of an address) stays, and a text area is added to.
    if (args.type === "retype") {
        const el = active();
        if (!el || globalThis.sidNodes?.[args.id] !== el || tag(el) !== "input" || !(editable(el) || secretField(el))) return false;
        const typed = globalThis.sidTyped ||= new WeakSet();
        const again = args.select && typed.has(el) && el.value !== "";
        typed.add(el);
        if (!again) return false;
        el.select();
        // An email or a number field tells no selection, so typing by script would add to it: it is emptied for that.
        if (args.scripted && el.selectionStart === null) setValue(el, "", 0, "deleteContentBackward");
        return true;
    }
    // A native dropdown (a select that shows one option): the one a click lands on, the node `id` of the map or the
    // point `x`, `y`, is given the keyboard as the click would give it, without the list a click opens, which on a Mac
    // is a native menu that holds the browser while it is open (`browse/tab/dropdown.rs`). With neither, whether the
    // control that has the keyboard is such a dropdown. Answers `{dropdown}`.
    if (args.type === "dropdown") {
        const one = el => tag(el || {}) === "select" && !el.multiple && !(el.size > 1) && !el.disabled;
        if (args.id == null && args.x == null) return {dropdown: one(active())};
        const node = args.id != null ? (globalThis.sidNodes || [])[args.id] : at(args.x, args.y)?.el;
        const el = node?.nodeType === 3 ? node.parentElement : node;
        const select = el?.closest?.("select");
        if (!select?.isConnected || !one(select)) return {dropdown: false};
        if (args.role && (role(select) !== args.role || args.name && label(select) !== args.name)) return {dropdown: false};
        select.focus({preventScroll: true});
        return {dropdown: active() === select};
    }
    if (args.type === "mouse") {
        const {event, x, y, button, held, clicks, modifiers} = args;
        if (event === "moved" && held) {
            // The press of a drag makes no click when it is let go.
            globalThis.sidPressed = null;
            return {error: "A drag needs a person's hand on this page."};
        }
        const hit = at(x, y);
        if (!hit) return {error: "Nothing is at that point of the page."};
        const {el} = hit;
        const which = {left: 0, middle: 1, right: 2}[button] ?? 0;
        const init = {
            view: view(el), clientX: hit.x, clientY: hit.y, button: which, buttons: held || 0, detail: clicks || 0,
            ...bits(modifiers || 0),
        };
        const pointer = {...init, pointerId: 1, pointerType: "mouse", isPrimary: true};
        if (event === "moved") {
            const was = globalThis.sidHover;
            if (was !== el) {
                if (was?.isConnected) {
                    fire(was, "pointerout", "PointerEvent", pointer);
                    fire(was, "mouseout", "MouseEvent", init);
                }
                fire(el, "pointerover", "PointerEvent", pointer);
                fire(el, "mouseover", "MouseEvent", init);
                globalThis.sidHover = el;
            }
            fire(el, "pointermove", "PointerEvent", pointer);
            fire(el, "mousemove", "MouseEvent", init);
            return true;
        }
        if (event === "pressed") {
            const down = fire(el, "pointerdown", "PointerEvent", pointer);
            const pressed = fire(el, "mousedown", "MouseEvent", init);
            // A press moves the focus to what it lands on, as a person's does, unless the page stopped it.
            if (down && pressed) {
                const target = el.closest?.(
                    "a[href], button, input, select, textarea, summary, [tabindex], [contenteditable=''], [contenteditable=true]",
                );
                if (typeof target?.focus === "function") target.focus({preventScroll: true});
                else active()?.blur?.();
            }
            globalThis.sidPressed = el;
            return true;
        }
        // Released: the release, and the click of the press it ends.
        fire(el, "pointerup", "PointerEvent", pointer);
        fire(el, "mouseup", "MouseEvent", init);
        const pressed = globalThis.sidPressed;
        globalThis.sidPressed = null;
        // A release with no press before it, or apart from it, makes no click.
        if (!pressed || pressed !== el && !pressed.contains?.(el) && !el.contains?.(pressed)) return true;
        if (which === 2) {
            fire(el, "contextmenu", "MouseEvent", init);
            return true;
        }
        if (tag(el) === "input" && el.type === "file") return {error: "A file picker needs a person's hand on this page."};
        fire(el, "click", "MouseEvent", init);
        if (clicks === 2) fire(el, "dblclick", "MouseEvent", init);
        return true;
    }
    if (args.type === "wheel") {
        const {x, y, dx, dy} = args;
        const hit = at(x, y);
        const el = hit?.el || document.scrollingElement || document.documentElement;
        if (fire(el, "wheel", "WheelEvent", {clientX: hit?.x ?? x, clientY: hit?.y ?? y, deltaX: dx, deltaY: dy, deltaMode: 0})) {
            let pane = el;
            const scrolls = node => (node.scrollHeight > node.clientHeight
                && /auto|scroll/.test(view(node).getComputedStyle(node).overflowY))
                || (node.scrollWidth > node.clientWidth && /auto|scroll/.test(view(node).getComputedStyle(node).overflowX));
            while (pane && pane !== pane.ownerDocument.documentElement && !scrolls(pane)) pane = pane.parentElement;
            const target = pane && pane !== pane.ownerDocument.documentElement ? pane : view(el);
            target.scrollBy({left: dx, top: dy, behavior: "instant"});
        }
        return true;
    }
    if (args.type === "key") {
        const parts = String(args.chord || "").split("+");
        const name = parts.pop() || "";
        const held = parts.map(part => part.toLowerCase());
        const mods = {
            altKey: held.some(part => ["alt", "option"].includes(part)),
            ctrlKey: held.some(part => ["control", "ctrl"].includes(part)),
            metaKey: held.some(part => ["meta", "cmd", "command"].includes(part)),
            shiftKey: held.includes("shift"),
        };
        const named = {Return: "Enter", Esc: "Escape", Left: "ArrowLeft", Right: "ArrowRight", Up: "ArrowUp",
            Down: "ArrowDown", Space: " ", Del: "Delete"};
        const key = named[name] || name;
        const code = key.length !== 1 ? key
            : /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : /[0-9]/.test(key) ? `Digit${key}` : key === " " ? "Space" : "";
        const el = active();
        const target = el || document.body;
        const init = {view: view(target), key, code, ...mods};
        const printable = key.length === 1 && !mods.ctrlKey && !mods.metaKey;
        let answer = true;
        if (fire(target, "keydown", "KeyboardEvent", init)) {
            if (printable) fire(target, "keypress", "KeyboardEvent", init);
            answer = keyAction(el, key, mods, printable);
        }
        fire(target, "keyup", "KeyboardEvent", init);
        return answer;
    }
    if (args.type === "text") return insertText(active(), String(args.text ?? ""));
    return {error: `No such input: ${args.type}`};
}
