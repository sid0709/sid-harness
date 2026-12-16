// Owned by one browser task. Research is untrusted data, never code.
Object.defineProperty(globalThis, "sid", {value: {
    pages: [], rows: [], columns: [],
    ingest(batches) {
        for (const batch of batches) {
            if (batch.columns.length && JSON.stringify(this.columns) !== JSON.stringify(batch.columns)) {
                this.columns = batch.columns;
                this.rows = [];
            }
            for (const page of batch.pages) {
                const url = page.url || page.asked;
                const existing = this.pages.findIndex(p => (p.url || p.asked) === url || (p.error && p.asked && p.asked === page.asked));
                if (existing < 0) this.pages.push(page);
                else if (!page.error || this.pages[existing].error || this.pages[existing].asked === page.asked) this.pages[existing] = page;
                if (!batch.columns.length) continue;
                const index = this.rows.findIndex(p => p.url === url);
                if (!page.values || page.error) {
                    if (index >= 0 && page.error && page.asked === this.rows[index].asked) this.rows.splice(index,1);
                    continue;
                }
                const row = {url, asked: page.asked, values: page.values, missing: page.missing || []};
                if (index < 0) this.rows.push(row);
                else this.rows[index] = row;
            }
        }
    },
    table(rows = this.rows) {
        return [this.columns.map(s => s.replace(/^~/, "")), ...rows.map(r => r.values.slice())];
    },
    check(rows = this.rows) {
        return { count: rows.length, unique: new Set(rows.map(r => r.url)).size,
            failed: this.pages.filter(p => p.error).map(p => p.asked),
            missing: rows.filter(r => r.values.some(v => v == null || v === ""))
                .map(r => [r.url, this.columns.filter((k,i) => r.values[i] == null || r.values[i] === "")]) };
    }
}});
