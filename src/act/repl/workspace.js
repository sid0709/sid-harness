// Owned by one browser task. Research is untrusted data, never code.
Object.defineProperty(globalThis, "sid", {value: {
    pages: [], rows: [], columns: [], datasets: [],
    ingest(batches) {
        for (const batch of batches) {
            if (batch.columns.length && JSON.stringify(this.columns) !== JSON.stringify(batch.columns)) {
                let data = this.datasets.find(d => JSON.stringify(d.columns) === JSON.stringify(batch.columns));
                if (!data) {
                    data = {columns: batch.columns, rows: []};
                    this.datasets.push(data);
                }
                this.columns = data.columns;
                this.rows = data.rows;
            }
            for (const page of batch.pages) {
                const url = page.url || page.asked;
                const existing = this.pages.findIndex(p => (page.asked && p.asked === page.asked) ||
                    (!page.error && !p.error && (p.url || p.asked) === url));
                if (existing < 0) this.pages.push(page);
                else if (!page.error || this.pages[existing].error || this.pages[existing].asked === page.asked) this.pages[existing] = page;
                if (!batch.columns.length) continue;
                const index = this.rows.findIndex(p => p.url === url || (p.asked && p.asked === page.asked));
                // A timeout, redirect, or less complete retry cannot erase a good row.
                if (!page.values || page.error) continue;
                const prior = this.rows[index];
                const values = page.values.map((v,i) => v == null || String(v).trim() === ""
                    ? (prior && prior.url === url ? prior.values[i] : "") : v);
                const missing = this.columns.filter((_,i) => values[i] == null || values[i] === "");
                const row = {url, asked: page.asked, inactive: !!page.inactive, values, missing};
                if (existing >= 0) {
                    this.pages[existing].values = values.slice();
                    this.pages[existing].missing = missing.slice();
                }
                if (index < 0) this.rows.push(row);
                else this.rows[index] = row;
            }
        }
    },
    table(rows = this.rows) {
        return [this.columns.map(s => s.replace(/^~/, "")), ...rows.map(r => r.values.slice())];
    },
    // Select fields by source name, independent of extraction order. Never zip
    // translated headers to a positional row or quietly trim to the target count.
    prepare(mapping, options = {}) {
        const headers = Object.keys(mapping);
        if (!headers.length) throw new Error("Choose at least one output column.");
        const normalize = s => String(s).replace(/^~/,"").trim().toLowerCase();
        const keys = this.columns.map(normalize);
        const fields = headers.map(header => {
            const name = normalize(mapping[header]);
            const index = keys.indexOf(name);
            if (index < 0 || index !== keys.lastIndexOf(name)) throw new Error("Unknown or ambiguous source column: "+name);
            return index;
        });
        if ((options.required || []).some(k => !headers.includes(k)))
            throw new Error("Required column not selected.");
        const data = [];
        const unique = new Set(), sources = new Set();
        const key = options.uniqueBy && headers.indexOf(options.uniqueBy);
        const group = options.groupBy && headers.indexOf(options.groupBy);
        if (key === -1 || group === -1) throw new Error("Choose an output header to group or deduplicate.");
        for (const row of options.rows || this.rows) {
            if (options.activeOnly && row.inactive) continue;
            if (!row.url || row.error || sources.has(row.url)) throw new Error("Check missing or duplicate source URL.");
            sources.add(row.url);
            const output = fields.map((i,j) => {
                const value = row.values[i];
                if (value == null || String(value).trim()==="") {
                    if (options.strict || j === key || (options.required || []).includes(headers[j]))
                        throw new Error("Missing "+headers[j]+" at "+row.url);
                    return "";
                }
                return value;
            });
            if (options.uniqueBy) {
                const id = normalize(output[key]);
                if (unique.has(id)) throw new Error("Duplicate "+options.uniqueBy+" at "+row.url);
                unique.add(id);
            }
            data.push(output);
        }
        if (!data.length || (options.count != null && (data.length > options.count ||
            (options.strict && data.length !== options.count))))
            throw new Error("Expected "+(options.count ?? "one or more")+" rows, got "+data.length);
        if (options.groupBy) data.sort((a,b) => String(a[group]) < String(b[group]) ? -1 : String(a[group]) > String(b[group]) ? 1 : 0);
        this.finalTable = [headers, ...data];
        return this.finalTable;
    },
    report(options = {}) {
        const mapping = Object.fromEntries(this.columns.map(c => [c.replace(/^~/, ""), c]));
        if (Object.keys(mapping).length !== this.columns.length) throw new Error("Ambiguous output columns.");
        return this.prepare(mapping, options);
    },
    check(rows = this.rows) {
        return { count: rows.length, unique: new Set(rows.map(r => r.url)).size,
            failed: this.pages.filter(p => p.error).map(p => p.asked),
            ...(this.pages.some(p=>p.error) ? {failures:this.pages.filter(p => p.error).map(p => [p.asked,p.failure || p.error,p.url])} : {}),
            ...(rows.some(r=>r.inactive) ? {inactive:rows.filter(r=>r.inactive).map(r=>r.url)} : {}),
            missing: rows.filter(r => r.values.some(v => v == null || v === ""))
                .map(r => [r.url, this.columns.filter((k,i) => r.values[i] == null || r.values[i] === "")]) };
    }
}});
