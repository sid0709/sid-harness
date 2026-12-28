---
name: google-sheets
description: For a Google Sheet: make one, read it, write a table, add rows, add or name sheets, with no tab.
keywords: google sheets, spreadsheet, sheet, cells, add a row, docs.google.com/spreadsheets
called: google spreadsheet
---
Which account: keep the /u/N/ of the address, or pass `{spreadsheetId, uid}` with the uid googleAccounts.list gives (google-accounts skill). A spreadsheet known by its name alone is found with googleDrive.search("type:spreadsheet title:\"...\"").

Reading (an eval, no origin needed, no tab)
```js
const url = "https://docs.google.com/spreadsheets/u/1/d/abc.../edit#gid=0";
const info = await googleSheets.getSpreadsheetInfo(url);   // {docTitle, sheets: [{name, gid, size: {rows, cols}}]}, the size of what a sheet holds
const sheet = await googleSheets.readSheet(url, "Costs");  // a sheet by its name or its gid; with none, the address's or the first
// → {name, gid, size, cells: [{cell: "B3", row: 3, col: 1, colLetter: "B", value, valueType: "string" | "number" | "boolean"}]}
console.log(await googleSheets.readCell(url, "Costs!B3")); // the value as the sheet shows it; "" for a blank cell
const all = await googleSheets.readAllSheets(url);         // every sheet, as readSheet gives it
return sheet.cells.slice(0, 50);
```
- Values are what the sheet shows (Sheets' own export, formatted as on the screen). Only cells that hold something are listed. Formulas, notes, comments and formats are not: open the sheet in a tab for those.
- Print what the task needs (a few rows, totals you computed), not every cell. When a read fails for want of access, try the other uids.

Writing (an eval with "origin" null)
```js
return await googleSheets.create("Title", sid.report(), 0);          // a new spreadsheet: its title, the rows with the headers first, the uid
return await googleSheets.append(url, [{ Day: "2026-12-28", Item: "Coffee", Amount: 4.5 }], { sheet: "Costs" });   // rows under the last one, by the headers or as lists
return await googleSheets.writeRange(url, "Costs!B2", rows);         // into cells there are, from this one on; true as a fourth argument writes over what stands there
return await googleSheets.addSheet(url, "Trips");                    // a new sheet in it; gives the one that is there when the name is taken
return await googleSheets.renameSheet(url, "Sheet1", "Costs");
```
- Use these first for any table, and write all rows in one call: no tab, no typing into the grid. sid.report() is the table that readers filled in from many pages; any rows of your own do as well.
- They write with the person's login and read the saved values back. verified:true is the proof: answer with the address it gives, how many rows there are, and which cells are blank, and look at nothing again. `shownAs` names cells whose format gives a value another look ("4.5" as "$4.50"). Look at the old values before you write over them.
- To add to a table, read its headers first, and give days and amounts in the way its rows have them.
- What was written stays in sid.finalTable, and the file in sid.lastSheet or sid.pendingSheet. When a write is cut short or its result is not sure, read the file before anything else, then go on in it with writeRange: never make it a second time, and never type the rows again.
- When the person's leave is asked for, run the same call again once they gave it. When the editor cannot be reached at all, say what failed, and that they can connect Google Sheets under Connected accounts.
- Codes and phone numbers keep their zeros and plus signs. Formulas, formats, and taking away rows or sheets are done in the sheet, in a tab.
