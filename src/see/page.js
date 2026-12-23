(operation, args) => {
    const clean = (value, limit = 262144) => String(value ?? "").replace(/\s+/g, " ").trim().slice(0, limit);
    const tag = el => el.localName;
    const linkDestination = el => tag(el) === "a" && el.hasAttribute("href") && !el.hasAttribute("download")
        && !el.matches("[aria-disabled=true], :disabled") && /^https?:/.test(el.href) ? el.href : "";
    const roles = {
        a: "link", button: "button", textarea: "textbox", select: "combobox", img: "img",
        summary: "button", option: "option", legend: "heading", iframe: "frame",
        h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading",
    };
    const role = el => {
        const explicit = el.getAttribute("role")?.split(/\s/)[0];
        if (explicit) return explicit;
        if (tag(el) === "a" && !el.hasAttribute("href")) return "";
        if (tag(el) === "input") {
            return { checkbox: "checkbox", radio: "radio", range: "slider", number: "spinbutton",
                button: "button", submit: "button", reset: "button", image: "button",
                file: "button", search: "searchbox" }[el.type] || "textbox";
        }
        if (el.isContentEditable && !el.parentElement?.isContentEditable) return "textbox";
        if (el.hasAttribute("onclick") || el.tabIndex >= 0 && el.hasAttribute("tabindex")) return "clickable";
        return roles[tag(el)] || "";
    };
    const label = el => {
        const root = el.getRootNode();
        const refs = (el.getAttribute("aria-labelledby") || "").split(/\s+/)
            .map(id => root.getElementById?.(id)?.textContent).filter(Boolean).join(" ");
        // A label drawn around its list holds the words of every option too, which are not the list's name.
        const labels = Array.from(el.labels || [], item => {
            const inner = tag(el) === "select" && item.contains(el) ? el.innerText : "";
            return (item.innerText || item.textContent).replace(inner, " ");
        }).join(" ");
        const inputButton = tag(el) === "input" && ["submit", "reset", "button"].includes(el.type);
        return clean(refs || el.getAttribute("aria-label") || labels || el.getAttribute("alt")
            || (inputButton ? el.value : "") || el.innerText || el.getAttribute("placeholder")
            || el.getAttribute("title") || (tag(el) === "input" && el.type === "submit" ? "Submit" : ""));
    };
    const value = el => {
        if (tag(el) === "input" && ["password", "hidden"].includes(el.type)) return "";
        if (tag(el) === "input" && el.type === "file") return clean(Array.from(el.files || [], file => file.name).join(", "));
        if (tag(el) === "select") return clean(Array.from(el.selectedOptions, option => option.text).join(", "));
        if (el.isContentEditable) return clean(el.innerText);
        return clean(el.value || el.getAttribute("aria-valuetext") || el.getAttribute("aria-valuenow"));
    };
    const box = node => {
        let rect = node.getBoundingClientRect();
        const point = { x: rect.x, y: rect.y, w: rect.width, h: rect.height };
        let view = (node.ownerDocument || node.startContainer.ownerDocument).defaultView;
        while (view && view !== window) {
            const frame = view.frameElement;
            if (!frame) break;
            rect = frame.getBoundingClientRect();
            point.x += rect.x + frame.clientLeft;
            point.y += rect.y + frame.clientTop;
            view = frame.ownerDocument.defaultView;
        }
        return point;
    };
    const active = () => {
        let el = document.activeElement;
        while (el) {
            const inner = el.shadowRoot?.activeElement || el.contentDocument?.activeElement;
            if (!inner || ["html", "body"].includes(tag(inner))) break;
            el = inner;
        }
        return el && !["html", "body"].includes(tag(el)) ? el : null;
    };
    // What shows of a box or a file input: itself, or its label where the page hides it to draw one of its own. Nothing for the rest.
    const shownFor = el => tag(el) === "input" && ["checkbox", "radio", "file"].includes(el.type) && [el, ...el.labels || []].find(node => {
        const b = box(node);
        return b.w > 4 && b.h > 4 && b.x + scrollX + b.w > 0 && node.ownerDocument.defaultView.getComputedStyle(node).visibility === "visible";
    });
    const editable = el => !!el && (el.isContentEditable || tag(el) === "iframe"
        || tag(el) === "textarea" && !el.readOnly && !el.disabled
        || tag(el) === "input" && !el.readOnly && !el.disabled
            && !["password", "hidden", "file", "checkbox", "radio", "button", "submit", "reset",
                "image", "color", "range"].includes(el.type));
    const secretField = el => !!el && tag(el) === "input" && el.type === "password"
        && !el.readOnly && !el.disabled;
    const measure = () => ({
        url: location.href, title: document.title, screenshot: "", revision: globalThis.sidLayoutRevision || 0,
        viewport: {
            width: innerWidth, height: innerHeight, scrollX, scrollY,
            pageWidth: document.scrollingElement?.scrollWidth || innerWidth,
            pageHeight: document.scrollingElement?.scrollHeight || innerHeight,
        },
        // Identity only. The actual contents of the focused input never travel with a measurement.
        focusId: Math.max(0, (globalThis.sidNodes || []).indexOf(active())),
        editable: editable(active()),
        offscreenEditor: (() => {
            const el = active();
            if (!editable(el) || !el.getBoundingClientRect) return false;
            const rect = box(el);
            return rect.y + rect.h < 0 || rect.x + rect.w < 0 || rect.x >= innerWidth || rect.y >= innerHeight;
        })(),
        // A password box, which only a private detail of the person's is typed into.
        secretField: secretField(active()),
        // Where the focused control is on the screen: what a private value typed into it is painted over at, in the
        // pictures the model is given.
        focusBox: (() => { const el = active(); return el?.getBoundingClientRect ? box(el) : null; })(),
        ...frames("focus", active(), {tag}),
        load: { drawn: !!document.body && document.readyState !== "loading", idle: document.readyState === "complete" },
    });

    if (operation === "measure") return measure();
    // Input with no real input, by script events (`page_input.js`, which the harness puts beside this function, as the others).
    if (operation === "input") return input(args, {active, tag, role, label, editable, secretField, ...events(active)});
    if (operation === "fill") {
        const kit = {active, tag, role, label, box, clean, editable, shownFor, refs: globalThis.sidNodes || [], ...events(active)};
        return fillIn(args, {...kit, ...chooseIn(kit)});
    }
    if (operation === "rest") return resting().rest(args);
    if (operation.startsWith("eval_")) return evalPage(operation, args, {tag, role, label, value, box, clean, active});
    if (operation === "cursor") {
        clearTimeout(globalThis.sidCursorTimer);
        let cursor = globalThis.sidCursor;
        if (!args) {
            cursor?.remove();
            return true;
        }
        if (!cursor) {
            cursor = globalThis.sidCursor = document.createElement("div");
            cursor.setAttribute("aria-hidden", "true");
            for (const [name, value] of Object.entries({
                all: "initial", position: "fixed", left: "0", top: "0", "z-index": "2147483647",
                "pointer-events": "none", width: "40px", height: "40px",
                transition: "transform 160ms cubic-bezier(.2,.75,.35,1)",
            })) cursor.style.setProperty(name, value, "important");
            // Sid's cursor: a dark rounded arrow in a purple-to-blue glow, its tip at (9, 9), the drawing of Sid's
            // `agent-cursor.svg`. Constructed as DOM nodes so it also works under Trusted Types.
            const shadow = cursor.attachShadow({mode: "closed"});
            const make = (tag, attributes, ...children) => {
                const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
                for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
                node.append(...children);
                return node;
            };
            const shape = "M9 13.02C8.31 10.64 10.06 8.1 12.51 8.68L27.04 14.12C29.87 15.23 30.03 19.57 26.59 20.31"
                + "C23.48 20.94 20.78 21.89 19.3 25.69C18.09 29.18 14.65 29.23 13.91 27.02Z";
            globalThis.sidCursorRing = make("circle", {
                cx: "9", cy: "9", r: "11", fill: "none", stroke: "#9f94f7", "stroke-width": "2", opacity: "0",
            });
            shadow.append(make("svg", {viewBox: "0 0 40 40", width: "40", height: "40", style: "overflow:visible"},
                make("defs", {},
                    make("linearGradient", {id: "glow", x1: "8", y1: "24", x2: "32", y2: "14", gradientUnits: "userSpaceOnUse"},
                        make("stop", {offset: "0", "stop-color": "#b86af2"}),
                        make("stop", {offset: "0.5", "stop-color": "#9f94f7"}),
                        make("stop", {offset: "1", "stop-color": "#79b6fa"})),
                    make("filter", {id: "soft", x: "-50%", y: "-50%", width: "200%", height: "200%"},
                        make("feGaussianBlur", {stdDeviation: "3"})),
                    make("filter", {id: "rim", x: "-20%", y: "-20%", width: "140%", height: "140%"},
                        make("feGaussianBlur", {stdDeviation: "0.45"}))),
                globalThis.sidCursorRing,
                make("path", {
                    d: shape, fill: "url(#glow)", stroke: "url(#glow)", "stroke-width": "8",
                    "stroke-linejoin": "round", filter: "url(#soft)",
                }),
                make("path", {
                    d: shape, fill: "none", stroke: "#7d5ce0", "stroke-width": "1.2",
                    "stroke-linejoin": "round", filter: "url(#rim)", opacity: "0.8",
                }),
                make("path", {d: shape, fill: "#262833"})));
        }
        const [x, y, click] = args;
        cursor.style.setProperty("transform", `translate(${x - 9}px,${y - 9}px)`, "important");
        if (!cursor.isConnected) document.documentElement?.append(cursor);
        if (click && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
            globalThis.sidCursorRing.animate([{opacity: 0.95}, {opacity: 0}], {duration: 350});
        }
        globalThis.sidCursorTimer = setTimeout(() => cursor.remove(), 60000);
        return true;
    }

    const refs = globalThis.sidNodes || [];
    if (operation === "frame_box") return frames(operation, args, {tag, box, refs});
    if (operation === "paste") {
        // `html`, `pieces` and `tables` are the Markdown of `text` as the host read it: what the editor is given, and the words of each
        // block and the cells of each table it must show after it. With `find`, the words are looked for in the page's fields and
        // editors, and the paste goes in their place in the one that holds them.
        const {target, text, table = [], replace, find = "", html = "", pieces = [], tables = []} = args;
        const normalize = input => String(input || "").replace(/\s+/g, " ").trim();
        const countOf = (haystack, needle) => needle ? haystack.split(needle).length - 1 : 0;
        const wanted = target && refs[target.id];
        const wantedName = wanted?.isConnected ? label(wanted) : "";
        let editor = active();
        let found = null;
        if (find) {
            const hits = findWords(normalize(find), {tag, editable, secretField});
            if (hits.length !== 1) {
                return {ok: false, error: hits.length
                    ? `The words to replace are on the page ${hits.length} times. Give more of the words around them.`
                    : "The words to replace are not on the page as written, within one paragraph, item, cell or field. Read the page and copy them as they stand."};
            }
            found = hits[0];
            editor = found.editor;
        }
        if (!editor || !editable(editor) || secretField(editor) || editor === document.body
            || !found && target && (!wanted?.isConnected || role(wanted) !== target.role
                || target.name && wantedName && wantedName !== target.name
                || !(wanted === editor || wanted.contains(editor)))) {
            return {ok: false, error: "The requested editor does not have focus. Inspect the page before inserting text."};
        }
        const plain = !editor.isContentEditable;
        if (plain && (tables.length || table.length || tag(editor) === "iframe")) {
            return {ok: false, error: "The focused editor cannot take this content."};
        }
        const owner = editor.ownerDocument;
        const selection = owner.getSelection();
        if (found) {
            found.select();
        } else if (!plain && !editor.contains(selection?.anchorNode)) {
            return {ok: false, error: "The insertion point is outside the requested editor."};
        }
        if (replace && (!wanted || !plain && editor.querySelector("p, div, table, [contenteditable]"))) {
            return {ok: false, error: "Replacing text requires a single field. Use the insertion point to add to a document."};
        }
        const surface = plain || replace ? editor : editor.closest('main, [role="main"]') || owner.body;
        const read = () => normalize(plain ? editor.value : surface.innerText);
        const before = read();
        if (replace && before === normalize(text) && !tables.length) return {ok: true};
        const shown = cells => Array.from(surface.querySelectorAll("table")).filter(grid =>
            grid.rows.length === cells.length && Array.from(grid.rows).every((row, y) =>
                row.cells.length === cells[y].length
                && Array.from(row.cells).every((cell, x) => normalize(cell.innerText) === normalize(cells[y][x])))).length;
        const tablesBefore = tables.map(shown);
        if (replace) {
            if (plain) {
                editor.select();
            } else {
                const range = owner.createRange();
                range.selectNodeContents(editor);
                selection.removeAllRanges();
                selection.addRange(range);
            }
        }
        const plainText = [text, ...table.map(row => row.join("\t"))].filter(Boolean).join("\n");
        const clipboard = new DataTransfer();
        clipboard.setData("text/plain", plainText);
        if (!plain && !replace && html) clipboard.setData("text/html", html);
        const useDefault = editor.dispatchEvent(new ClipboardEvent("paste", {
            clipboardData: clipboard, bubbles: true, cancelable: true, composed: true,
        }));
        // Some editors handle paste themselves. Run the browser's editing command only if the
        // event was unhandled, produced no change, and focus still belongs to this editor.
        const settled = () => new Promise(resolve => setTimeout(resolve, 100));
        return settled().then(async () => {
            // The body of a frame is an editor of its own in some pages, and then the frame has the keyboard.
            const holds = active() === editor || active()?.contentDocument?.body === editor;
            if (useDefault && holds && read() === before) {
                if (plain || replace || !html) owner.execCommand("insertText", false, plainText);
                else owner.execCommand("insertHTML", false, html);
                await settled();
            }
            const after = read();
            // Each block's words in order, whatever the editor shows between them (a bullet, a number).
            let from = 0;
            const inOrder = pieces.map(normalize).every(piece => {
                const at = after.indexOf(piece, from);
                from = at + piece.length;
                return at >= 0;
            });
            const hasText = replace ? after === normalize(text) : inOrder;
            const hasTables = tables.every((cells, index) => shown(cells) > tablesBefore[index]);
            const words = normalize(find);
            const gone = !find || normalize(text).includes(words) || countOf(after, words) < countOf(before, words);
            return hasText && hasTables && gone && (after !== before || tables.length)
                ? {ok: true}
                : {ok: false, error: "The editor did not confirm the full insertion. Inspect the text and table before adding anything again."};
        });
    }
    if (operation === "scroll") {
        const [x, y, absolute, id] = args;
        const el = refs[id];
        if (id && !el?.isConnected) return false;
        if (el && absolute) el.scrollIntoView({block: "center", inline: "nearest", behavior: "instant"});
        else if (absolute) window.scrollTo({left: x, top: y, behavior: "instant"});
        else {
            let pane = el;
            while (pane && (y === 0 || !/auto|scroll/.test(pane.ownerDocument.defaultView.getComputedStyle(pane).overflowY)
                || pane.scrollHeight <= pane.clientHeight) && (x === 0
                || !/auto|scroll/.test(pane.ownerDocument.defaultView.getComputedStyle(pane).overflowX)
                || pane.scrollWidth <= pane.clientWidth)) pane = pane.parentElement;
            (pane || el?.ownerDocument.defaultView || window).scrollBy({left: x, top: y, behavior: "instant"});
        }
        return true;
    }
    if (operation === "target" || operation === "read") {
        const [id, reveal] = operation === "target" ? args : [args, false];
        const node = refs[id];
        if (!node?.isConnected) return null;
        if (operation === "read") {
            const text = clean(node.innerText ?? node.textContent, 262144);
            const href = node.nodeType === Node.ELEMENT_NODE ? linkDestination(node) : "";
            return href ? {text, href} : text;
        }
        const el = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
        if (!el) return null;
        const viewportBox = shown => {
            const b = box(shown);
            return {
                left: Math.max(0, b.x), top: Math.max(0, b.y),
                right: Math.min(innerWidth, b.x + b.w), bottom: Math.min(innerHeight, b.y + b.h),
            };
        };
        const visible = ({left, top, right, bottom}) => left < right && top < bottom;
        const identity = {role: role(el), name: label(el)};
        // A click on its label works a control as one on itself does, but for a link or another control inside the label.
        const labels = Array.from(el.labels || []);
        const reaches = hit => el.contains(hit)
            || labels.some(item => item.contains(hit)) && [null, el].includes(hit.closest("a[href], button, input, select, textarea"));
        // A disabled control takes no click, wherever it is hit. One only marked as disabled may answer a click that reaches it.
        const off = marks => el.matches(marks) ? {disabled: true} : {};
        let seen = false;
        search: for (const shown of [el, ...labels]) {
            let area = viewportBox(shown);
            if (reveal && !visible(area)) {
                shown.scrollIntoView({block: "nearest", inline: "nearest", behavior: "instant"});
                area = viewportBox(shown);
            }
            if (!visible(area)) continue;
            // Validate the hit in the element's own root and in each enclosing frame or shadow root.
            const layers = [];
            for (let current = shown; current;) {
                const root = current.getRootNode();
                const rect = current.getBoundingClientRect(), offset = box(current);
                layers.push({ current, root, dx: rect.x - offset.x, dy: rect.y - offset.y });
                if (root === document) break;
                current = root.host || root.defaultView?.frameElement;
                if (!current) continue search;
            }
            seen = true;
            const {left, top, right, bottom} = area;
            // A sticky header can cover the center without covering the whole target.
            for (const [across, down] of [[.5, .5], [.5, .85], [.5, .15], [.15, .5], [.85, .5],
                [.15, .85], [.85, .85], [.15, .15], [.85, .15]]) {
                const x = left + (right - left) * across, y = top + (bottom - top) * down;
                if (layers.every(({current, root, dx, dy}) => {
                    const hit = root.elementFromPoint?.(x + dx, y + dy);
                    return hit && (current === shown ? reaches(hit) : current.contains(hit));
                })) {
                    return {...identity, x, y, ...off(":disabled")};
                }
            }
        }
        return seen ? {...identity, covered: true, href: linkDestination(el), ...off(":disabled,[aria-disabled=true]")} : identity;
    }
    // Where a node is on the screen, in view or not: a text, which has no box of its own, by the lines it is written in.
    if (operation === "box") {
        const node = refs[args];
        if (!node?.isConnected) return null;
        if (node.nodeType === Node.ELEMENT_NODE) return box(node);
        const lines = node.ownerDocument.createRange();
        lines.selectNodeContents(node);
        return box(lines);
    }
    if (operation === "file_control") {
        // The file control the node is or holds: itself, the control of its label, the one file input
        // inside it, or the one it points at with aria-controls. Exactly one: a node near two is
        // neither of them.
        const [id, wantedRole, wantedName] = args;
        const node = refs[id];
        if (!node?.isConnected || node.nodeType !== Node.ELEMENT_NODE) return null;
        if (role(node) !== wantedRole || wantedName && label(node) !== wantedName) return null;
        const fileInput = el => !!el && el.tagName === "INPUT" && (el.type || "").toLowerCase() === "file";
        if (fileInput(node)) return node;
        if (fileInput(node.control)) return node.control;
        const inside = Array.from(node.querySelectorAll('input[type="file"]'));
        if (inside.length === 1) return inside[0];
        const named = (node.getAttribute("aria-controls") || "").split(/\s+/).filter(Boolean)
            .map(name => node.ownerDocument.getElementById(name)).filter(fileInput);
        return named.length === 1 ? named[0] : null;
    }
    if (operation === "choose") {
        const el = active();
        const wanted = clean(args).toLowerCase();
        if (!wanted || tag(el || {}) !== "select" || el.disabled) return null;
        // Visible labels take precedence over internal codes (including zero-based dates).
        const options = Array.from(el.options).filter(o => !o.matches(":disabled"));
        const option = options.find(o => clean(o.label).toLowerCase() === wanted)
            || options.find(o => clean(o.value).toLowerCase() === wanted);
        if (!option) return null;
        if (el.multiple) option.selected = true;
        else el.selectedIndex = option.index;
        el.dispatchEvent(new Event("input", {bubbles: true, composed: true}));
        el.dispatchEvent(new Event("change", {bubbles: true}));
        return clean(option.label);
    }

    if (!globalThis.sidLayoutObserver) {
        globalThis.sidLayoutRevision = 0;
        globalThis.sidLayoutObserver = new MutationObserver(changes => {
            const changed = changes.some(change => change.type === "attributes" ||
                [...change.addedNodes, ...change.removedNodes].some(node =>
                    node.nodeType === Node.ELEMENT_NODE && node !== globalThis.sidCursor));
            if (changed) globalThis.sidLayoutRevision++;
        });
        globalThis.sidLayoutObserver.observe(document, {
            subtree: true, childList: true, attributes: true,
            attributeFilter: ["hidden", "open", "inert", "aria-hidden", "aria-expanded"],
        });
    }
    const {watch} = resting();
    watch(document);
    const focused = active();
    const result = measure();
    const nodes = [];
    globalThis.sidNodes = [null];
    globalThis.sidMap = nodes;
    const required = [];
    const visited = new Set();
    let frameCount = 0;
    function add(node, name, semantic, b, depth, frame, extra = {}) {
        const {x, y, w, h} = b;
        const id = nodes.length + 1;
        nodes.push({id, role: semantic, name, x: x + scrollX, y: y + scrollY, w, h, depth, frame, ...extra});
        globalThis.sidNodes.push(node);
    }
    function walk(node, depth, frame, inControl = false) {
        if (nodes.length >= 1600 || visited.size >= 18000 || depth > 80 || visited.has(node)) return;
        visited.add(node);
        if (node.nodeType === Node.TEXT_NODE) {
            const name = clean(node.textContent, 262144);
            if (!name || inControl) return;
            const range = node.ownerDocument.createRange();
            range.selectNodeContents(node);
            const b = box(range);
            if (b.w && b.h) add(node, name, "text", b, depth, frame);
            return;
        }
        if (node.nodeType !== Node.ELEMENT_NODE) return;
        const el = node;
        if (el === globalThis.sidCursor || ["style", "script", "noscript", "template"].includes(tag(el))
            || el.getAttribute("aria-hidden") === "true" || el.inert) return;
        const style = el.ownerDocument.defaultView.getComputedStyle(el);
        const shown = shownFor(el);
        if (!shown && (style.display === "none" || style.visibility !== "visible" || style.opacity === "0")) return;
        let semantic = role(el);
        const b = box(shown || el);
        const pane = /auto|scroll/.test(style.overflowY) && el.clientHeight > 0 && el.scrollHeight > el.clientHeight + 8;
        if (!semantic && pane && el !== el.ownerDocument.scrollingElement) semantic = "pane";
        if (semantic && b.w && b.h) {
            const name = label(el);
            const states = [];
            if (el === focused) states.push("focused");
            if (el.matches(":disabled,[aria-disabled=true]")) states.push("disabled");
            if (el.required || el.getAttribute("aria-required") === "true") states.push("required");
            for (const state of ["checked", "selected", "pressed", "expanded", "invalid", "readonly"]) {
                if (el[state] === true || el.getAttribute("aria-" + state) === "true") states.push(state);
            }
            const kind = tag(el) === "input" ? el.type : "";
            const fieldValue = value(el);
            add(el, name, semantic, b, depth, frame, {
                states, value: fieldValue, kind,
                ...(kind === "file" ? {takes: clean([el.accept, el.multiple ? "several files" : ""].filter(Boolean).join(", ")).slice(0, 160)} : {}),
                href: tag(el) === "a" && /^https?:/.test(el.href) ? el.href : "",
                ...(pane ? {scroll: {top: el.scrollTop, view: el.clientHeight, height: el.scrollHeight, label: clean(el.getAttribute("aria-label"))}} : {}),
                ...frames("sealed", el, {tag}),
            });
            if (states.includes("required") && !states.includes("disabled") && name) {
                const manual = kind === "password" || kind === "file";
                const checkable = semantic === "checkbox" || semantic === "radio";
                const answered = checkable ? states.includes("checked") : manual ? !!el.value : !!fieldValue;
                required.push({label: name, answered, y: b.y + scrollY});
            }
            if (tag(el) === "select") {
                for (const option of Array.from(el.options).slice(0, 60)) {
                    const own = box(option);
                    add(option, clean(option.label), "option", own.w && own.h ? own : {x: b.x, y: b.y, w: 0, h: 0}, depth + 1, frame,
                        {states: option.selected ? ["selected"] : []});
                }
            }
        }
        if (tag(el) === "iframe") {
            const body = el.contentDocument?.body;
            if (body) watch(el.contentDocument), walk(body, depth + 1, ++frameCount);
        }
        if (el.shadowRoot) watch(el.shadowRoot);
        const children = tag(el) === "select" ? [] : el.shadowRoot?.childNodes || (tag(el) === "slot" && el.assignedNodes().length
            ? el.assignedNodes() : el.childNodes);
        const labeled = semantic && !["pane", "region", "group", "form", "main", "navigation"].includes(semantic);
        for (const child of children) walk(child, depth + (semantic ? 1 : 0), frame, inControl || labeled);
    }
    if (document.body) walk(document.body, 0, 0);
    if (!result.load.drawn && nodes.some(node => node.name &&
        (node.role === "heading" || node.role === "text" && node.name.length >= 32))) {
        result.load.drawn = true;
    }
    if (focused) {
        const b = box(focused);
        result.focus = {tag: tag(focused), type: focused.type || "", label: label(focused), value: value(focused),
            ...(typeof focused.checked === "boolean" ? {checked: focused.checked} : {}),
            options: Array.from(focused.options || [], item => clean(item.label)).slice(0, 60),
            required: !!focused.required, multiple: !!focused.multiple,
            ...(focused.ownerDocument === document ? {...b, x: b.x + scrollX, y: b.y + scrollY} : {})};
    }
    result.page = {nodes};
    result.required = required;
    return result;
}
