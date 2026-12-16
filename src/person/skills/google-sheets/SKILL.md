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
- Use these functions first for any table. They use the signed-in session and check the saved values. Do not open a new tab, type TSV or drive the grid manually.
- For parallel research, inspect sid.check() and compare the row count, missing fields and source URLs before writing. Keep the table in JS. Pass an array of equally sized rows of plain values, including any header.
```js
return await googleSheets.create("Company research", sid.table(), 0);
```
- For an existing sheet or a partial result use its exact URL with gid and the first cell, e.g. `return await googleSheets.writeRange(url, "B2", sid.table())`. For intentional replacement only, inspect the old values first and pass true as the fourth argument. Formulas require a separate editing workflow.
- A change may be held for approval. Repeat the same call when approved. Only report success with verified:true and include the returned URL. If a file was created but verification failed, keep its URL and read the sheet again. Never repeat creation after an uncertain response.
