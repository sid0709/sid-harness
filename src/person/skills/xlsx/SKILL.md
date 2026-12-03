---
name: xlsx
description: Read this when a task reads, builds or edits an Excel (.xlsx) workbook: in the browser that goes through a web spreadsheet, and the grid is a canvas.
keywords: excel, xlsx, workbook, spreadsheet, formulas, csv
---
You have no file editor: a workbook is read, built or changed in a web spreadsheet in a tab (the person's own, already signed in). The google-sheets skill says how to move, type and read in one.

- Opening an .xlsx the person has: import it (File > Import > Upload in the web spreadsheet, or open it from their drive with that spreadsheet). A file in the vault is attached to a form with upload, not opened by you. read_document does not read .xlsx files.
- Before you change a workbook that is not yours to replace, work in a copy (File > Make a copy) unless the person asked for the original to be changed. Keep other sheets, formulas and the workbook's own conventions as they are. Hidden sheets, rows and columns may hold the inputs of a formula: look before you delete or insert rows and columns, and do not do it widely unless the task needs it.
- Building one: headers in the first row, one kind of value in a column, no empty rows inside the data, units in the header ("Revenue ($mm)"). Type values cell by cell (Tab right, Enter down). Identifiers and years are text, not numbers: a leading zero or a long code must stay as typed (start it with an apostrophe).
- Formulas start with "=". Refer to cells instead of typing a constant into a formula (=B5*(1+$B$6), not =B5*1.05), and use SUM, AVERAGE and the like so a result follows its inputs. Look at the result on the screen: none of #REF!, #DIV/0!, #VALUE!, #N/A or #NAME? may be left, and a total must be the number you expect. Never say a formula calculated something until you have seen its result.
- Getting the file: File > Download > Microsoft Excel (.xlsx), or comma-separated values for one sheet. Name it as the task asks first.
- Say which sheet and which cells an answer is read from.
