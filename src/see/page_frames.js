(operation, args, {tag, box, refs}) => {
    // What the page script of a page knows of the frames in it that show another site's document. Chromium runs such
    // a frame in a process of its own, and the script cannot enter it (`contentDocument` is null): the platform runs
    // the page script there as well, and the harness joins the two maps (`browse/frames.rs`). `page.js` calls this
    // with the helpers it needs.
    const sealed = el => !!el && tag(el) === "iframe" && !el.contentDocument;
    if (operation === "focus") {
        // Whether this document has the keyboard, and whether it passed it on to such a frame: the frame's own
        // script then says what has it there.
        return {hasFocus: !!document.hasFocus?.(), sealedFocus: sealed(args)};
    }
    if (operation === "sealed") {
        // The inner box of such a frame, against the frame element's own box, and its size: what the harness
        // matches with the frame the platform reads.
        const el = args;
        if (!sealed(el)) return {};
        return {sealed: {dx: el.clientLeft, dy: el.clientTop, w: el.clientWidth, h: el.clientHeight, src: el.src || ""}};
    }
    if (operation === "frame_box") {
        // Where such a frame's document is on the screen now, in the viewport's pixels, and the viewport's size.
        const el = refs[args];
        if (!el?.isConnected || !sealed(el)) return null;
        const b = box(el);
        return {x: b.x + el.clientLeft, y: b.y + el.clientTop, w: el.clientWidth, h: el.clientHeight,
            vw: innerWidth, vh: innerHeight};
    }
    return null;
}
