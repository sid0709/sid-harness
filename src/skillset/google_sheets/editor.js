async options => {
    const start = performance.now();
    const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
    const stats = {polls:0, sent:false, cancelled:false, frames:0,
        width: globalThis.innerWidth, height: globalThis.innerHeight};
    let frame, last = start;
    const sample = () => {
        const now = performance.now();
        if (!stats.frames++) stats.firstFrameMs = Math.round(now-start);
        stats.maxFrameGapMs = Math.max(stats.maxFrameGapMs || 0, Math.round(now-last));
        last = now;
        if (now-start < 16000) frame = globalThis.requestAnimationFrame(sample);
    };
    frame = globalThis.requestAnimationFrame?.(sample);
    const finish = (reason, result) => {
        if (frame != null) globalThis.cancelAnimationFrame?.(frame);
        stats.maxFrameGapMs = Math.max(stats.maxFrameGapMs || 0, Math.round(performance.now()-last));
        return {...result, diagnostics:{...stats, reason, elapsedMs:Math.round(performance.now()-start)}};
    };
    if (location.hostname === "accounts.google.com")
        return finish("signed_out", {signedOut:"Sign in to Google Sheets."});
    if (location.origin !== "https://docs.google.com")
        return finish("origin", {failed:"Unexpected editor origin. No paste sent."});
    const id = () => location.pathname.match(/^\/spreadsheets\/(?:u\/\d+\/)?d\/([\w-]+)\/edit(?:\/|$)/)?.[1];
    const gid = () => new URLSearchParams(location.hash.slice(1)).get("gid") ||
        new URLSearchParams(location.search).get("gid") || "0";
    const correctSheet = () => {
        const active = document.querySelector(".docs-sheet-tab-active, .docs-sheet-tab[aria-selected=true]");
        const tab = active?.id?.match(/^sheet-button-(\d+)$/)?.[1];
        stats.activeTabKnown = tab != null;
        return gid()===options.gid && (tab == null || tab===options.gid);
    };
    const selected = () => {
        const box = document.querySelector("input#t-name-box, #t-name-box input, .waffle-name-box input, input.waffle-name-box") ||
            document.querySelector("#t-name-box, .waffle-name-box");
        const value = (box?.value || box?.getAttribute?.("aria-valuetext") || box?.textContent || "")
            .trim().replaceAll("$","").toUpperCase();
        stats.nameBox = !!box;
        stats.cellPresent = /^[A-Z]{1,3}[1-9]\d{0,7}$/.test(value);
        return value === options.first;
    };
    const editorTarget = () => {
        const grid = document.querySelector(".cell-input[contenteditable=true], .cell-input [contenteditable=true], #waffle-grid-container [contenteditable=true], .waffle-cell-editor [contenteditable=true]");
        if (grid) {stats.target="grid"; return grid;}
        for (const frame of document.querySelectorAll?.("iframe.docs-texteventtarget-iframe,iframe.waffle-texteventtarget-iframe") || []) {
            const doc = frame.contentDocument;
            const input = doc?.querySelector("[contenteditable=true]") || (doc?.designMode==="on" && doc.body);
            if (input) {stats.target="iframe"; return input;}
        }
        stats.target="none";
        return null;
    };
    const matches = () => id()===options.id && correctSheet() && selected();
    // Sheets says in a box that it took no paste, as it does while a sheet's cells are still on their way (a sheet that is not the
    // first, 2026-12-28): the box is closed, for it stands in the way, and the paste is tried again.
    const refusal = () => [...(document.querySelectorAll?.(".jfk-alert,[role=alertdialog]") || [])]
        .find(box => box.getClientRects?.().length);
    const close = box => {
        const button = [...box.querySelectorAll("button,[role=button]")].find(b => b.innerText?.trim());
        for (const kind of ["mousedown","mouseup","click"])
            button?.dispatchEvent(new MouseEvent(kind,{bubbles:true,cancelable:true,button:0}));
    };
    let reason="document_missing";
    while (performance.now()-start < (stats.refusals ? 24000 : 16000)) {
        stats.polls++;
        Object.assign(stats, {interactive:document.readyState!=="loading", complete:document.readyState==="complete",
            hidden:!!document.hidden, focused:!!document.hasFocus?.(), hasId:!!id(), gidMatch:correctSheet()});
        if (id() && options.create) return finish("created", {url:location.href});
        if (id() && id()!==options.id) return finish("id_mismatch",{failed:"The editor switched spreadsheets. No paste sent."});
        const editor = editorTarget();
        stats.selected = selected();
        reason = !id() ? "document_missing" : !stats.gidMatch ? "gid_mismatch" :
            !stats.interactive ? "loading" : !stats.nameBox ? "name_box_missing" :
            !stats.selected ? "selection_mismatch" : !editor ? "editor_missing" : "ready";
        if (reason==="ready") {
            await pause(350);
            if (!editor.isConnected || !matches()) {reason="selection_changed";continue;}
            try {
                const data = new DataTransfer();
                const quote = s => /[\t"\n]/.test(s) ? '"' + s.replaceAll('"','""') + '"' : s;
                data.setData("text/plain", options.rows.map(row => row.map(quote).join("\t")).join("\n"));
                const table = document.createElement("table");
                for (const row of options.rows) {
                    const tr = table.insertRow();
                    for (const value of row) {
                        const td = tr.insertCell();
                        td.setAttribute("data-sheets-value",JSON.stringify({"1":2,"2":value}));
                        td.style.whiteSpace = "pre-wrap";
                        td.textContent = value;
                    }
                }
                data.setData("text/html",table.outerHTML);

                editor.focus({preventScroll:true});
                if (!matches() || !editor.isConnected) return finish("selection_changed",{failed:"Selection changed. No paste sent."});
                const event = new ClipboardEvent("paste", {clipboardData:data, bubbles:true, cancelable:true, composed:true});
                // What the cell shows is how a paste that was taken is known: a refusal can take seconds to be said.
                const shown = () => editor.textContent?.trim() || "";
                const before = shown(), first = options.rows[0][0].trim();
                const taken = () => shown() && (shown()===first || shown()!==before);
                stats.sent=true;
                stats.cancelled=editor.dispatchEvent(event)===false || !!event.defaultPrevented;
                const sent = performance.now();
                while (!refusal() && !taken() && performance.now()-sent < 5000) await pause(50);
                stats.takenMs = Math.round(performance.now()-sent);
                const box = refusal();
                if (!box) return finish("dispatched",{sent:true});
                const said = (box.innerText || "").replace(/\s+/g," ").trim().slice(0,160);
                close(box);
                stats.sent = false;
                stats.refusals = (stats.refusals || 0) + 1;
                if (performance.now()-start > 18000)
                    return finish("refused",{failed:"Google Sheets took no paste ("+said+"). No paste sent."});
                await pause(600);
                continue;
            } catch {
                return finish("dispatch_error",{failed:stats.sent?"Paste acknowledgement lost.":"Could not prepare clipboard. No paste sent."});
            }
        }
        await pause(150);
    }
    return finish(reason,{failed:"Sheets editor timed out ("+reason+"). No paste sent."});
}
