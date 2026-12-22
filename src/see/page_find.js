(words, {tag, editable, secretField}) => {
    // Where the fields and editors of a page hold `words` (with one space for any white space), each place with how to
    // select it: what a paste that goes in the place of words needs. They are looked for in this document, its open
    // shadow roots and its frames of the same origin. `page.js` calls this for its `paste` with `find`.
    const hits = [];
    const flatten = chars => {
        let flat = "", space = true;
        const map = [];
        for (const [c, place] of chars) {
            if (/\s/.test(c)) {
                if (!space) { flat += " "; map.push(place); }
                space = true;
            } else { flat += c; map.push(place); space = false; }
        }
        return {flat, map};
    };
    const look = (editor, chars, select) => {
        const {flat, map} = flatten(chars);
        for (let at = flat.indexOf(words); at >= 0; at = flat.indexOf(words, at + 1)) {
            hits.push({editor, select: () => select(map[at], map[at + words.length - 1])});
        }
    };
    const roots = root => [root, ...Array.from(root.querySelectorAll("*"))
        .flatMap(el => [el.shadowRoot, tag(el) === "iframe" && el.contentDocument])
        .filter(Boolean)
        .flatMap(roots)];
    for (const root of roots(document)) {
        for (const field of root.querySelectorAll("input, textarea")) {
            if (!editable(field) || secretField(field)) continue;
            look(field, Array.from(String(field.value || ""), (c, i) => [c, i]), (first, last) => {
                field.focus();
                field.setSelectionRange(first, last + 1);
            });
        }
        for (const editor of root.querySelectorAll("[contenteditable]")) {
            if (!editor.isContentEditable || editor.parentElement?.isContentEditable) continue;
            const owner = editor.ownerDocument;
            const chars = [];
            const walker = owner.createTreeWalker(editor, NodeFilter.SHOW_TEXT);
            for (let node = walker.nextNode(); node; node = walker.nextNode()) {
                for (let i = 0; i < node.data.length; i++) chars.push([node.data[i], [node, i]]);
            }
            look(editor, chars, ([startNode, startAt], [endNode, endAt]) => {
                editor.focus();
                const range = owner.createRange();
                range.setStart(startNode, startAt);
                range.setEnd(endNode, endAt + 1);
                const selection = owner.getSelection();
                selection.removeAllRanges();
                selection.addRange(range);
            });
        }
    }
    return hits;
}
