// Where a control of the map is pressed: a place of it on the screen that a pointer reaches, or that it is covered or
// disabled. `page.js` calls this as `press(kit)` for its `target`, and `page_eval.js` asks it of what covers a control.
({role, label, box, linkDestination}) => {
    const WORKED = "a[href], button, input, select, textarea, label, summary, iframe, [role=button], [role=link], [role=checkbox], [role=radio], [role=switch], [role=tab], [role=menuitem], [role=option], [onclick], [tabindex]";
    // Whether what a pointer hits over `el` is how the page has `el` worked: a control or a frame laid over it that
    // nobody can see. A page draws a sign-in button or a file picker of its own and lays the real one over it, clear; a
    // person presses what they see and the clear one takes it. Two runs of 2026-12-23 were told such a button is
    // covered, five times, and one of them left for another control. A clear sheet over more than this one control
    // works none of them, and a layer that can be seen covers what it hides.
    const standsIn = (hit, el) => {
        const worked = hit.closest?.(WORKED);
        if (!worked || worked.matches(":disabled, [aria-disabled=true]")) return false;
        let seen = 1, over = null, around = hit;
        for (; around && !around.contains(el); around = around.parentElement) {
            seen *= Number(around.ownerDocument.defaultView.getComputedStyle(around).opacity);
            over = around;
        }
        if (!around || !over?.contains(worked) || seen > .05) return false;
        return !Array.from(around.querySelectorAll("*")).some(other => !over.contains(other) && !el.contains(other)
            && !other.contains(el) && role(other) && role(other) !== "img" && label(other));
    };
    const target = (node, reveal) => {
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
                    return hit && (current === shown ? reaches(hit) || standsIn(hit, el) : current.contains(hit));
                })) {
                    return {...identity, x, y, ...off(":disabled")};
                }
            }
        }
        return seen ? {...identity, covered: true, href: linkDestination(el), ...off(":disabled,[aria-disabled=true]")} : identity;
    };
    return {standsIn, target};
}
