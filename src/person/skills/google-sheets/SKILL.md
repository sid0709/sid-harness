---
name: google-sheets
description: Read this when a task reads or fills a Google Sheet: read its sheets and cells with no tab (the person's login), and write cells in a tab.
keywords: google sheets, spreadsheet, sheet, cells, docs.google.com/spreadsheets, 스프레드시트, 구글 시트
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

Writing (a tab: `(await googleSheets.editUrl(url)).url`, opened with new_tab)
- The grid is drawn on a canvas: read cells with the functions above, before and after you write.
- Click the name box (left of the formula bar, showing the active cell such as A1), type an address (B5, or a range A1:D10) and press Enter to go there. Meta+j also moves the cursor to it.
- Select the first cell, type its value, then press Tab to go right or Enter to go down. Enter after a row of Tabs returns to the column where the row began. A block of values: the paste action with a table.
- A formula starts with "=". A value that must stay text starts with an apostrophe. Numbers and dates are read by the sheet's own locale.
- Read a cell's old value before you replace it, and change only the cells you were asked to change. Meta+z undoes a mistake. After writing, read the cells again with readSheet: the values are in the cells you meant.
- Shortcuts: bold Meta+b, italic Meta+i, underline Meta+u, comment Meta+Alt+m, new sheet Shift+F11.

To get a file: File > Download, then Microsoft Excel (.xlsx), comma-separated values, or PDF.
