// Keep the exact table available even if approval interrupts this evaluation.
// A retry may target the existing file, never silently create a second copy.
(() => {
    const create=googleSheets.create, write=googleSheets.writeRange;
    const stage = table => {
        if (Array.isArray(table)) sid.finalTable = table.map(row=>Array.isArray(row)?row.slice():row);
    };
    googleSheets.create = (title,table,...args) => {
        stage(table);
        const key=JSON.stringify([title,args[0] ?? 0]);
        if (sid.pendingSheet?.key===key)
            throw new Error("Check the existing file before retrying. Use googleSheets.writeRange with sid.finalTable. "+(sid.pendingSheet.url || "Check recent files."));
        try {
            const result=create(title,table,...args);
            sid.lastSheet=result.url;
            return result;
        } catch (error) {
            const message=String(error);
            const url=message.match(/https:\/\/docs\.google\.com\/spreadsheets\/(?:u\/\d+\/)?d\/[\w-]+\/edit(?:#[\w=&]+)?/)?.[0];
            if (url || /check recent files/i.test(message)) {
                sid.pendingSheet={key,url};
                if (url) sid.lastSheet=url;
            }
            throw error;
        }
    };
    googleSheets.writeRange = (url,start,table,...args) => {
        stage(table);
        const result=write(url,start,table,...args);
        sid.lastSheet=result.url;
        if (sid.pendingSheet?.url===url) sid.pendingSheet=null;
        return result;
    };
})();
