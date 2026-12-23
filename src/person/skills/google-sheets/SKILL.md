---
name: google-sheets
description: For a Google Sheet: make one, write and check a table, or read cells, with no tab.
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

Writing (an eval with "origin" null)
```js
return await googleSheets.create("Title", sid.report(), 0);          // a new spreadsheet: its title, the rows with the headers first, the uid
return await googleSheets.writeRange(url, "B2", rows);               // into one there is, from this cell on; true as a fourth argument writes over what stands there
```
- Use these first for any table, and write all rows in one call: no tab, no typing into the grid. sid.report() is the table that readers filled in from many pages; any rows of your own do as well.
- They write with the person's login and read the saved values back. verified:true is the proof: answer with the address it gives, how many rows there are, and which cells are blank. Look at the old values before you write over them.
- What was written stays in sid.finalTable, and the file in sid.lastSheet or sid.pendingSheet. When a write is cut short or its result is not sure, read the file before anything else, then go on in it with writeRange: never make it a second time, and never type the rows again.
- When the person's leave is asked for, run the same call again once they gave it. When the editor cannot be reached at all, say what failed, and that they can connect Google Sheets under Connected accounts.
- Formulas are typed in the sheet, in a tab.
