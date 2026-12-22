// The events a person's hand gives a page, given by script: what `page_input.js` (input on a page that takes none from
// outside) and `page_fill.js` (a form filled in one go) both use. `page.js` calls this as `events(active)`.
active => {
    const view = el => el?.ownerDocument?.defaultView || window;
    // The control the keyboard was given to, and its value at that time or when the page was last told of a change.
    let entered = null;
    // An event of the element's own window, which bubbles and may be cancelled; false when the page cancelled it.
    const fire = (el, type, kind, init = {}) => {
        if (type === "change" && entered?.el === el) entered.value = el.value;
        const Kind = view(el)[kind] || globalThis[kind] || view(el).Event || globalThis.Event;
        return el.dispatchEvent(new Kind(type, {bubbles: true, cancelable: true, composed: true, ...init}));
    };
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

    // The keyboard goes to a control and leaves it, and the page is told of both. The browser says nothing of it to a page that is
    // not the one with the system's keyboard (the person writes in Sid's own panel meanwhile), nor that what was typed there has
    // changed: such a page is given the events it missed, since it checks and keeps a field when it is left.
    const unheard = (el, kinds, act) => {
        const missed = new Set(el ? kinds : []);
        const hear = ({type}) => missed.delete(type);
        for (const kind of missed) el.addEventListener(kind, hear, true);
        act();
        for (const kind of kinds) el?.removeEventListener(kind, hear, true);
        return missed;
    };
    const left = (el, missed, edited, relatedTarget = null) => {
        if (!missed.has("blur")) return;
        if (edited && missed.has("change")) fire(el, "change", "Event", {cancelable: false});
        fire(el, "blur", "FocusEvent", {bubbles: false, cancelable: false, relatedTarget});
        fire(el, "focusout", "FocusEvent", {cancelable: false, relatedTarget});
    };
    const edited = el => entered?.el === el && entered.value !== el?.value;
    const enter = el => {
        const old = active();
        if (old !== el) {
            const changed = edited(old);
            let missed;
            const quiet = unheard(el, ["focus"], () => {
                missed = unheard(old, ["blur", "change"], () => el.focus({preventScroll: true}));
            });
            if (active() !== el) return false;
            if (old) left(old, missed, changed, el);
            if (quiet.has("focus")) {
                fire(el, "focus", "FocusEvent", {bubbles: false, cancelable: false, relatedTarget: old});
                fire(el, "focusin", "FocusEvent", {cancelable: false, relatedTarget: old});
            }
        }
        if (entered?.el !== el) entered = {el, value: el.value};
        return true;
    };
    const leave = () => {
        const el = active();
        if (el) {
            const changed = edited(el);
            left(el, unheard(el, ["blur", "change"], () => el.blur()), changed);
        }
        entered = null;
    };

    // A person's click on an element, wherever it is and whatever lies over it: the pointer comes, is pressed (which moves the
    // keyboard there, unless the page stops it) and let go. A list the page draws opens on one of these, and each on another. A page
    // that stops the pointer's press gets no press of the mouse after it, as from the browser.
    const press = el => {
        const b = el.getBoundingClientRect();
        const at = {view: view(el), clientX: b.x + b.width / 2, clientY: b.y + b.height / 2, button: 0, detail: 1};
        const pointer = {...at, pointerId: 1, pointerType: "mouse", isPrimary: true};
        for (const type of ["over", "move"]) {
            fire(el, `pointer${type}`, "PointerEvent", pointer);
            fire(el, `mouse${type}`, "MouseEvent", at);
            if (type === "over") {
                fire(el, "pointerenter", "PointerEvent", {...pointer, bubbles: false, cancelable: false});
                fire(el, "mouseenter", "MouseEvent", {...at, bubbles: false, cancelable: false});
            }
        }
        const down = fire(el, "pointerdown", "PointerEvent", {...pointer, buttons: 1});
        if (down && fire(el, "mousedown", "MouseEvent", {...at, buttons: 1})) {
            const takes = el.closest("a[href], button, input, select, textarea, summary, [tabindex], [contenteditable]");
            if (takes) enter(takes);
        }
        fire(el, "pointerup", "PointerEvent", pointer);
        if (down) fire(el, "mouseup", "MouseEvent", at);
        fire(el, "click", "MouseEvent", at);
    };
    return {view, fire, setValue, press, enter, leave};
}
