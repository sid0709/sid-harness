---
name: google-sheets
description: Read this when a task reads or fills a Google Sheet: create a spreadsheet, write and verify a table, or read cells with the signed-in account.
keywords: google sheets, spreadsheet, sheet, cells, docs.google.com/spreadsheets, 스프레드시트, 구글 시트, 구글시트
---
Which account: keep the /u/N/ of the address, or pass `{spreadsheetId, uid}` with the uid googleAccounts.list gives (google-accounts skill).

Reading (an eval, no origin needed, no tab)
```js
const url = "https://docs.google.com/spreadsheets/u/1/d/abc.../edit#gid=0";
const info = await googleSheets.getSpreadsheetInfo(url);   // {docTitle, sheets: [{name, gid, gridId, size: {rows, cols}}]}
const sheet = await googleSheets.readSheet(url, info.sheets[1].gid);   // the gid of the address, or the first sheet, when none is given
// → {name, gid, size, cells: [{cell: "B3", row: 3, col: 1, colLetter: "B", value, valueType: "string" | "number" | "boolean"}]}
console.log(await googleSheets.readCell(url, "B3"));      // the value as the sheet shows it; "" for a blank cell
const all = await googleSheets.readAllSheets(url);         // every sheet, as readSheet gives it
return sheet.cells.slice(0, 50);
```
- Values are what the sheet shows (Sheets' own export, formatted as on the screen). Only cells that hold something are listed. Formulas, notes, comments and formats are not: open the sheet in a tab for those.
- Print what the task needs (a few rows, totals you computed), not every cell. When a read fails for want of access, try the other uids.

Writing in eval with null origin
- Use these functions first for any table. They prefer connected Sheets access for the matching signed-in account, otherwise use the session, and verify the saved values on the server. Do not open a new tab, type TSV or drive the grid manually.
- For parallel research, ask for extract columns in the desired final order and language. After extraction, write all supported rows together, even with unavailable details. Do not re-query the same sources, write headers separately, or transcribe rows. Leave unknowns blank. Use strict:true only for an explicit no-gaps requirement. sid.report() uses the extraction headers. Group only when requested and use actual header names.
```js
return await googleSheets.create("Company research", sid.report({uniqueBy:"회사명",groupBy:"제품 카테고리"}), 0);
```
- A verified result already includes a server comparison. Report the link, actual count and missing cells, then finish if this was the last deliverable. Never fabricate missing details.
- For an existing sheet or a partial result use its exact URL with gid and the first cell, e.g. `return await googleSheets.writeRange(url, "B2", sid.table())`. For intentional replacement only, inspect the old values first and pass true as the fourth argument. Formulas require a separate editing workflow.
- A change may be held for approval. Repeat the same call when approved. Only report success with verified:true and include the returned URL. If a file was created but verification failed, keep its URL and read the sheet again. Never repeat creation after an uncertain response.

- The latest write input stays in sid.finalTable. After interruption inspect sid.lastSheet and sid.pendingSheet. After a confirmed creation and failed paste, read the existing file and use googleSheets.writeRange(sid.lastSheet, "A1", sid.finalTable). Never retype the rows or retry a write with an uncertain result before checking the server. If the editor remains unavailable, explain the specific failure and how to opt in to Google Sheets under Connected accounts.
