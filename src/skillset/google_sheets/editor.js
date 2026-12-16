async options => {
    if (location.hostname === "accounts.google.com") return {signedOut: "Sign in to Google Sheets."};
    if (location.origin !== "https://docs.google.com") return {failed: "Unexpected editor origin."};
    const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
    const until = performance.now() + 24000;
    const id = () => location.pathname.match(/^\/spreadsheets\/(?:u\/\d+\/)?d\/([\w-]+)\/edit/)?.[1];
    const gid = () => new URLSearchParams(location.hash.slice(1)).get("gid") ||
        new URLSearchParams(location.search).get("gid") || "0";
    const current = () => document.querySelector("#t-name-box, .waffle-name-box input, input.waffle-name-box");
    const selected = () => current()?.value?.replaceAll("$","").toUpperCase() === options.first;
    while (performance.now() < until) {
        if (id() && options.create) return {url: location.href};
        if (id() && id() !== options.id) return {failed:"The editor switched spreadsheets."};
        if (id() && gid() === options.gid && selected() && document.readyState === "complete") {
            const editor = document.querySelector(".cell-input[contenteditable=true], .cell-input [contenteditable=true], #waffle-grid-container [contenteditable=true]");
            if (editor) {
                // Let the editor finish installing its handlers before the single paste.
                await pause(350);
                if (!editor.isConnected || !selected() || gid() !== options.gid || id() !== options.id) continue;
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
                if (!selected() || gid() !== options.gid || id() !== options.id) return {failed:"Selection changed."};
                editor.dispatchEvent(new ClipboardEvent("paste", {clipboardData:data, bubbles:true, cancelable:true, composed:true}));
                return {sent:true};
            }
        }
        await pause(150);
    }
    return {failed:"The editor did not show the requested sheet and start cell. No paste sent."};
}
