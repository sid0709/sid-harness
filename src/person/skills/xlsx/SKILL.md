---
name: xlsx
description: For an Excel (.xlsx) workbook or a CSV table to be read, made or changed.
keywords: excel, xlsx, workbook, spreadsheet, formulas, csv
called: excel
---
Work on the file itself, with the files tool and python, not in a page.

Reading
- files, "read": the cells of every sheet, as they show. Say which sheet and which cells an answer is from. A workbook behind a link, in a mail or on a drive becomes a file with a download action first.
- Reckon over many rows in a program, on the table as .csv (files, "convert"), never in your head.

Making one
- Write the table as .csv and convert it to .xlsx, in the same answer. The headers in the first row, the unit in the header, one kind of value in a column, no empty rows inside. Numbers as plain digits (4.99, never $4.99 or 1,200): others are words, which no sum counts.
- A cell that begins with = is a formula (=SUM(B2:B6), =B2*C2, =IF(B2>10,"dear","cheap")): a total is always one. The answer says how many there are, what each came to, and which cells were kept as words because their formula is not taken here.
- Several sheets: write them as Markdown (.md), for each a heading with its name and its table under it, and convert that. A formula reaches another sheet as 'Its name'!B2.
- Products, prices and people the person did not name are examples: say so in the answer. Do not search for real ones unless they asked for real ones.

Changing one
- One that holds only values: write its table anew, with what changes, and convert it.
- One with charts, a look to keep, or formulas of others: in the web spreadsheet the person is signed in to. Import it, work in a copy unless they asked for the original to be changed, and get the file with its File > Download. Refer to cells in a formula, not to a number typed into it. Hidden sheets, rows and columns may feed a formula: look before you take any out. In the end none of #REF!, #DIV/0!, #VALUE!, #N/A or #NAME? may be left, and a total is what you have seen it to be.
