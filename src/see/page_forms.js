// The forms of a page as the run's secure form needs them (`see/forms.rs`, `browse/tab/private_form.rs`): the fields that a person sees and
// types in, what HTML says each is for, where they are sent and by which button. `page.js` calls this as `formsOf(kit)` for its `forms` and
// `form_field` operations. What a field is for is told by its marks and by where it stands, never by a word of the page. No value leaves
// this script, and none is given to it: of what a field holds it says how long it is.
({tag, role, label, box, clean, active, veil, numbered, enter, leave, setValue}) => {
    const TYPED = ["text", "email", "tel", "url", "number", "password", "search"];
    const LANDMARKS = "main, section, article, aside, header, footer, nav, search, dialog, fieldset, [role=main], [role=region], [role=banner], [role=navigation], [role=search], [role=form], [role=dialog]";
    const MOST_ELEMENTS = 40000, MOST_NAME = 120;
    // What stands between the letters of a number or a date, and which a page may put there or take away.
    const BETWEEN = /[\s\-./()+,]/g;

    const attribute = (el, name) => el.getAttribute(name) || "";
    const marks = el => attribute(el, "autocomplete").toLowerCase().split(/\s+/);
    const styled = el => el.ownerDocument.defaultView.getComputedStyle(el);
    // A name as plain text of one line, without the marks that turn the direction of what is written after it.
    const plain = name => clean(String(name || "").replace(/[\u0000-\u001f\u007f-\u009f\u200b\u202a-\u202e\u2066-\u2069]/g, " "), MOST_NAME);

    // The elements a part of the page is drawn in, from the inside out, through shadow trees.
    const chains = new Map();
    const chain = el => {
        if (!chains.has(el)) {
            const above = [];
            for (let at = el; (at = at.assignedSlot || at.parentElement || at.getRootNode().host);) above.push(at);
            chains.set(el, above);
        }
        return chains.get(el);
    };
    const within = (el, around) => el === around || chain(el).includes(around);

    // Everything in `node` in the order it is drawn. A form with a field named "children" has that field for its `children`.
    const everything = (node, found) => {
        const slotted = tag(node) === "slot" ? node.assignedNodes() : [];
        for (const el of node.shadowRoot?.childNodes || (slotted.length ? slotted : node.childNodes)) {
            if (el.nodeType !== Node.ELEMENT_NODE) continue;
            if (found.length >= MOST_ELEMENTS) return found;
            found.push(el);
            everything(el, found);
        }
        return found;
    };

    // Whether a part of the page lies wholly outside of one that cuts off what does not fit in it: a step of a form that is not its turn.
    const cut = (inner, at, {overflowX, overflowY}) => {
        const hides = how => /hidden|clip/.test(how);
        if (!hides(overflowX) && !hides(overflowY)) return false;
        const outer = at.getBoundingClientRect();
        const away = (from, size, start, room) => from + size <= start + 1 || from >= start + room - 1;
        return hides(overflowX) && away(inner.x, inner.width, outer.x, outer.width) || hides(overflowY) && away(inner.y, inner.height, outer.y, outer.height);
    };
    // Whether a person can see it, on the screen or by scrolling there.
    const shows = el => {
        if (styled(el).visibility !== "visible") return false;
        for (let part = el, seen = 1; part;) {
            // Where it is, or the part it can be scrolled to in; whether what is around it holds it (`fixed` is held by nothing); and whether it is
            // lifted out of the page, which is cut off by nothing it is not placed in.
            let place = part.getBoundingClientRect(), held = true, lifted = false;
            if (place.width <= 4 || place.height <= 4) return false;
            for (const at of [part, ...chain(part)]) {
                const style = styled(at);
                seen *= Number(style.opacity);
                if (style.display === "none" || seen < .05 || at.inert || attribute(at, "aria-hidden") === "true") return false;
                lifted &&= style.position === "static";
                if (at !== part && held && !lifted && !["html", "body"].includes(tag(at))) {
                    if (cut(place, at, style)) return false;
                    if (/auto|scroll/.test(style.overflowX + style.overflowY)) place = at.getBoundingClientRect();
                }
                held &&= style.position !== "fixed";
                lifted ||= style.position === "absolute";
            }
            const view = part.ownerDocument.defaultView;
            if (place.x + view.scrollX + place.width <= 0 || place.y + view.scrollY + place.height <= 0) return false;
            // A frame is a part of the page around it.
            part = view.frameElement;
        }
        return true;
    };
    const off = el => el.matches(":disabled, [aria-disabled=true]");
    const typable = el => (tag(el) === "textarea" || tag(el) === "input" && TYPED.includes(el.type))
        && !el.readOnly && !off(el) && attribute(el, "aria-readonly") !== "true";
    const searches = el => el.type === "search" || role(el) === "searchbox" || chain(el).some(at => tag(at) === "search" || role(at) === "search");

    // A button, or what a page made one of.
    const presses = el => {
        if (tag(el) === "button") return el.type !== "reset";
        if (tag(el) === "input") return ["submit", "image", "button"].includes(el.type);
        return tag(el) !== "summary" && ["button", "clickable"].includes(role(el));
    };
    const submits = el => tag(el) === "button" ? el.type === "submit" : tag(el) === "input" && ["submit", "image"].includes(el.type);
    const formOf = el => el.form || chain(el).find(at => tag(at) === "form") || null;
    const level = (one, other) => {
        const a = box(one), b = box(other);
        return Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) > Math.min(a.h, b.h) / 2;
    };
    // Whether a button only does something to a field or opens something: HTML says so, or it stands in the field.
    const serves = (el, fields) => ["aria-pressed", "aria-expanded", "aria-haspopup", "aria-checked"].some(name => el.hasAttribute(name))
        || fields.some(field => {
            const a = box(el), b = box(field), x = a.x + a.w / 2, y = a.y + a.h / 2;
            return field.id && attribute(el, "aria-controls").split(/\s+/).includes(field.id) || x > b.x && x < b.x + b.w && y > b.y && y < b.y + b.h;
        });

    // Whether HTML says of a field by itself that no model is to read it.
    const secret = el => veil.password(el) || marks(el).some(mark => mark === "one-time-code" || mark.startsWith("cc-"));
    // The part of the page that a field without a form is a form with: the smallest one with a button. A password box has one of its own for its
    // letters often, and what stands with a password box a button of its own: those belong to the part around them.
    const home = (el, loose, buttons) => {
        const above = chain(el), end = above.findIndex(ends);
        const parts = end < 0 ? above : above.slice(0, end + 1);
        const own = parts.findIndex(at => buttons.some(button => within(button, at)));
        if (own < 0) return parts.at(-1) || el;
        const inside = buttons.filter(button => within(button, parts[own]));
        if (searches(el) || !inside.every(button => level(button, el))) return parts[own];
        return parts.slice(own + 1).find((at, index, rest) => {
            const others = loose.filter(other => other !== el && within(other, at));
            return secret(el) ? others.length || buttons.some(button => !inside.includes(button) && within(button, at))
                : index < rest.length - 1 && others.some(secret);
        }) || parts[own];
    };

    const ends = at => tag(at) === "form" || tag(at) === "body" || at.matches(LANDMARKS);
    // The button of fields that HTML ties to none: the one after them, when there is no other that it could be.
    const only = (els, buttons, last, order) => {
        const likely = buttons.filter(el => order.get(el) > last && shows(el) && !serves(el, els) && !els.some(other => within(other, el)));
        const outer = likely.filter(el => !likely.some(other => other !== el && within(el, other)));
        for (const at of chain(els[0]).filter(at => els.every(el => within(el, at)))) {
            const inside = outer.filter(el => within(el, at)), [one] = inside;
            const named = inside.filter(el => attribute(el, "type") === "submit");
            if (named.length === 1) return named[0];
            if (inside.length > 1) return null;
            if (one && (!els.some(el => level(one, el)) || els.length > 1 && els.every(el => level(one, el)))) return one;
            // One beside a field may be for that field alone, as the one that shows the letters of a password box: it is the form's when there is
            // none after it.
            if (ends(at)) return one && !els.some(veil.dots) ? one : null;
        }
        return null;
    };
    // The button that Enter presses in a form: the first one that submits it, wherever it stands, and whether or not it can be pressed yet.
    const button = (form, fields, buttons, order) => {
        const els = fields.map(([el]) => el), last = Math.max(...fields.flat().map(el => order.get(el)));
        const submitting = form ? buttons.filter(el => el.form === form && submits(el)) : [];
        if (!submitting.length) return only(els, buttons.filter(el => formOf(el) === form), last, order);
        const [first] = submitting;
        // A form around a whole page has more than one thing to send, and Enter may be for another of them.
        if (order.get(first) < last && submitting.some(el => order.get(el) > last)) return null;
        return shows(first) && !serves(first, els) ? first : null;
    };

    // The fields one after the other, each with its boxes: a code has a row of boxes often, which take a character each.
    const rows = els => {
        const alike = (a, b) => a.type === b.type && level(a, b) && Math.abs(box(a).w - box(b).w) <= 4 && Math.abs(box(a).h - box(b).h) <= 4;
        const code = el => marks(el).includes("one-time-code");
        const found = [];
        for (let at = 0; at < els.length;) {
            const first = els[at];
            let end = at + 1;
            while (els[end] && alike(first, els[end]) && (els[end].maxLength === 1 || code(first) && code(els[end]))) end++;
            // The first box may take the whole of it, when it is pasted.
            const one = end - at >= 3 && (first.maxLength === 1 || code(first) || !(first.maxLength > 0 && first.maxLength < end - at));
            found.push(els.slice(at, one ? end : at + 1));
            at = one ? end : at + 1;
        }
        return found;
    };

    // The words before a field that has no label.
    const caption = el => {
        for (let at = el, level = 0; at && level < 4; at = chain(at)[0], level++) {
            for (let before = at.previousSibling; before; before = before.previousSibling) {
                const drawn = before.nodeType === Node.ELEMENT_NODE;
                if (drawn && [before, ...everything(before, [])].some(other => typable(other) || presses(other) || tag(other) === "textarea")) return "";
                if (drawn ? !before.getBoundingClientRect().height : before.nodeType !== Node.TEXT_NODE) continue;
                const words = plain(drawn ? before.innerText : before.textContent);
                if (words) return words;
            }
        }
        return "";
    };
    const nameOf = els => {
        const [first] = els;
        // The text of a box of several lines is what it holds, and would be read as a part of its label.
        const holds = tag(first) === "textarea" && first.textContent;
        const own = plain(holds ? attribute(first, "aria-label") || caption(first) || attribute(first, "placeholder") : label(first));
        if (els.length > 1) {
            const around = chain(first).filter(at => els.every(el => within(el, at))).slice(0, 4);
            const group = around.find(at => tag(at) === "fieldset" || role(at) === "group");
            const legend = group && Array.from(group.childNodes).find(at => tag(at) === "legend");
            const named = group && (attribute(group, "aria-label") || attribute(group, "aria-labelledby") ? label(group) : legend?.innerText);
            return plain(named) || caption(around[0] || first) || own;
        }
        return own || caption(first);
    };

    const kinds = fields => {
        const passwords = fields.map(([el]) => veil.password(el));
        const found = fields.map((els, at) => {
            const names = els.flatMap(marks);
            if (names.some(name => name.startsWith("cc-"))) return "card";
            if (names.includes("one-time-code")) return "code";
            // Pages give the name of a new password to any field that the browser is to leave alone: it says something of a password box only.
            if (passwords[at]) return names.includes("new-password") ? "newPassword" : "password";
            if (els.length > 1) return "code";
            return names.includes("username") ? "username" : "other";
        });
        const first = found.findIndex(kind => kind === "password" || kind === "newPassword");
        const before = first > 0 && fields[first - 1][0];
        if (before && found[first - 1] === "other" && tag(before) === "input" && !["username", "card"].some(kind => found.includes(kind))) found[first - 1] = "username";
        return found;
    };

    // Which part of a payment card HTML says each field takes: none where several share one, as those that take four digits each of a number.
    const PARTS = new Map([["cc-name", "holder"], ["cc-number", "number"], ["cc-exp", "expiry"], ["cc-exp-month", "month"], ["cc-exp-year", "year"], ["cc-csc", "code"]]);
    const partsOf = fields => {
        const said = fields.map(els => els.flatMap(marks).map(name => PARTS.get(name)).find(Boolean) || null);
        return said.map((part, at) => {
            if (said.indexOf(part) !== said.lastIndexOf(part)) return null;
            // The year has room for its last two digits often, and no more.
            return part === "year" && fields[at][0].maxLength === 2 ? "shortYear" : part;
        });
    };

    // Whether something that is no part of a form lies over all of it that is on the screen.
    const covered = (els, around) => {
        let seen = 0;
        const under = el => {
            const {x, y, width, height} = el.getBoundingClientRect(), {innerWidth, innerHeight} = el.ownerDocument.defaultView;
            const points = [.5, .1, .9].map(at => [x + width * at, y + height / 2]).filter(([x, y]) => x >= 0 && y >= 0 && x < innerWidth && y < innerHeight);
            if (!points.length) return true;
            seen++;
            return points.every(point => {
                const hit = el.ownerDocument.elementFromPoint(...point);
                return hit && !within(hit, around) && !within(el, hit) && !Array.from(el.labels || []).some(item => within(hit, item));
            });
        };
        return els.every(under) && seen > 0;
    };

    // The address of a document: one that was written into a frame has that of the page around it.
    const address = page => {
        const {href} = page.defaultView.location, frame = page.defaultView.frameElement;
        return href.startsWith("about:") && frame ? address(frame.ownerDocument) : href;
    };
    const sendsTo = (form, pressed) => {
        const named = form && (pressed && submits(pressed) && attribute(pressed, "formaction") || attribute(form, "action"));
        if (!named) return "";
        try {
            const {protocol, origin, pathname, href} = new URL(named, form.baseURI);
            return protocol === "javascript:" ? "" : /^https?:$/.test(protocol) ? origin + pathname : href;
        } catch {
            return "";
        }
    };

    const formsIn = page => {
        const all = everything(page.body, []), order = new Map(all.map((el, at) => [el, at]));
        const typed = all.filter(el => typable(el) && shows(el)), buttons = typed.length ? all.filter(presses) : [];
        const loose = typed.filter(el => !formOf(el));
        const free = loose.length ? buttons.filter(el => !formOf(el) && shows(el) && !loose.some(field => within(field, el))) : [];
        const groups = new Map();
        for (const el of typed) {
            const around = formOf(el) || home(el, loose, free);
            groups.set(around, [...groups.get(around) || [], el]);
        }
        const found = Array.from(groups, ([around, els]) => {
            // A search box is no part of what a form with something private asks for.
            const asked = els.some(secret) ? els.filter(el => !searches(el)) : els;
            const form = tag(around) === "form" ? around : null;
            const fields = rows(asked.length ? asked : els);
            return {around, form, fields, kinds: kinds(fields), parts: partsOf(fields), button: button(form, fields, form ? buttons : free, order)};
        });
        const inside = all.filter(el => tag(el) === "iframe" && el.contentDocument?.body && shows(el)).map(el => el.contentDocument);
        return [...found.map(form => ({...form, page})), ...inside.flatMap(formsIn)];
    };

    // The boxes of each field that was told of, by its number.
    const told = globalThis.sidFields ||= new Map();
    const list = () => {
        told.clear();
        return formsIn(document).map(({around, form, fields, kinds, parts, button, page}) => ({
            id: numbered(around),
            url: address(page),
            page: page === document ? "" : location.href,
            sendsTo: sendsTo(form, button),
            fields: fields.map((els, at) => {
                const id = numbered(els[0]);
                told.set(id, els);
                return {
                    id, kind: kinds[at], card: parts[at], name: nameOf(els), boxes: els.length, masked: els.every(veil.dots),
                    required: els.some(el => el.required || attribute(el, "aria-required") === "true"),
                    holds: els.reduce((sum, el) => sum + el.value.length, 0),
                };
            }),
            button: button && {id: numbered(button), name: plain(label(button))},
            covered: covered(fields.flat(), around),
        }));
    };

    // One thing done to a field that was told of, or to a button: `enter` gives its box `at` the keyboard, with nothing left in the field when it
    // is the first; `length` says how much it holds; `empty` takes that out; `leave` takes the keyboard from it; `able` says whether a button can
    // be pressed. Null when it is not on the page any more.
    const field = ({id, act, at = 0}) => {
        if (act === "able") {
            const el = globalThis.sidNodes?.[id];
            return el?.isConnected && shows(el) ? !off(el) : null;
        }
        const els = told.get(id);
        if (!els?.every(el => el.isConnected && shows(el))) return null;
        const held = () => els.map(el => el.value).join("");
        const empty = () => els.filter(el => el.value).forEach(el => setValue(el, "", 0, "deleteContentBackward"));
        if (act === "leave") leave();
        if (act === "empty") empty();
        if (act === "enter") {
            const el = els[at];
            if (!el || !typable(el) || !enter(el)) return {entered: false};
            if (at === 0) empty();
            // A page may move the keyboard when a field is emptied.
            if (!enter(el)) return {entered: false};
            el.select?.();
            return {entered: active() === el, length: held().length};
        }
        const words = held();
        return {length: words.length, core: words.replace(BETWEEN, "").length, open: els.some(typable), full: els.every(el => el.maxLength > 0 && el.value.length >= el.maxLength)};
    };
    return {list, field};
}
