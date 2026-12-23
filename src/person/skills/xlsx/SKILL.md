---
name: xlsx
description: For an Excel (.xlsx) workbook or a CSV table to be read, made or changed.
keywords: excel, xlsx, workbook, spreadsheet, formulas, csv
---
Work on the file itself, with the files tool and python, not in a page.

Reading
- files, "read": the cells of every sheet, as they show. Say which sheet and which cells an answer is from. A workbook behind a link, in a mail or on a drive becomes a file with a download action first.
- Reckon over many rows in a program, on the table as .csv (files, "convert"), never in your head.

Making one
- Write the table as .csv and convert it to .xlsx: one sheet, with values and no formulas. The headers in the first row, the unit in the header, one kind of value in a column, no empty rows inside.

Changing one
- One that holds only values: write its table anew, with what changes, and convert it.
- One with formulas, charts, several sheets or a look to keep: in the web spreadsheet the person is signed in to. Import it, work in a copy unless they asked for the original to be changed, and get the file with its File > Download. Refer to cells in a formula, not to a number typed into it. Hidden sheets, rows and columns may feed a formula: look before you take any out. In the end none of #REF!, #DIV/0!, #VALUE!, #N/A or #NAME? may be left, and a total is what you have seen it to be.
