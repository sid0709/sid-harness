---
name: google-sheets
description: Read this when a task reads or fills a Google Sheet: open it in a tab, jump to a cell by address, type values with Tab and Enter; the grid is a canvas, read it from the screenshot.
keywords: google sheets, spreadsheet, sheet, cells, docs.google.com/spreadsheets
---
Which account: the google-accounts skill; keep /u/N/ in the address.

Reading
- The grid is drawn on a canvas: the page map holds the sheet tabs and the toolbar, not the cells. Read cells from the screenshot, scrolling the grid and looking again for long data.
- A plain table is often available: https://docs.google.com/spreadsheets/d/<id>/gviz/tq?tqx=out:html&gid=<the sheet's gid, from its address after #gid=>. It is HTML that the page map reads. If it asks for access or a sign-in it is not available to this account: say so.

Moving and writing
- Click the name box (left of the formula bar, showing the active cell such as A1), type an address (B5, or a range A1:D10) and press Enter to go there. Meta+j also moves the cursor to it.
- Select the first cell, type its value, then press Tab to go right or Enter to go down. Do this cell by cell. Enter after a row of Tabs returns to the column where the row began.
- A formula starts with "=". A value that must stay text starts with an apostrophe. Numbers and dates are read by the sheet's own locale.
- Read a cell's old value before you replace it, and change only the cells you were asked to change. Meta+z undoes a mistake. After writing, look at the screenshot: the values are in the cells you meant.
- Shortcuts: bold Meta+b, italic Meta+i, underline Meta+u, comment Meta+Alt+m, new sheet Shift+F11.

To get a file: File > Download, then Microsoft Excel (.xlsx), comma-separated values, or PDF.
