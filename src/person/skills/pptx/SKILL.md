---
name: pptx
description: For a PowerPoint (.pptx) deck to be read, made or changed.
keywords: powerpoint, pptx, slides, deck, presentation, slide deck
called: powerpoint, power point
---
Work on the file itself, with the files tool, not in a page. For a deck in Google Slides, the google-slides skill makes one there.

Reading
- files, "read": the words of every slide. A deck behind a link, in a mail or on a drive becomes a file with a download action first.

Making one
1. Plan it: a slide for each main point, in order. What the person did not tell you (names, figures, an address) is never made up and no reason to ask first: write what can be said, put [address] where it is missing, and say in the answer which places are theirs to fill in.
2. Write the slides as Markdown and convert them, both in the same answer: files, "write" deck.md, then "convert" to deck.pptx.
```
# Title of the deck
The line under it, on the title slide

## Title of a slide
- a point, one line long
  - a smaller one under it
Notes: what the speaker says, with the detail

## A slide with a table
| Item | Price |
| --- | --- |
| Tea | 4.50 |
```
3. Three to six points to a slide. Read what the answer says it holds: the order is right, and nothing is missing.
- Pictures, charts and a template of the person's are not put in here: say so, and make the rest.
- When a PDF of the slides will do: write them as a web page, one page to a slide, and convert that.

Changing one
- One made here, or with nothing but words: read it, write its Markdown anew with what changes, and convert it under a new name.
- One with pictures, notes, layouts or a look to keep: with python-pptx in a program when the computer has it, changing only what was asked. Else in the web slides editor the person is signed in to: work in a copy, unless they asked for the original to be changed, click a box and type it whole, look at every slide in the end, and get the file with File > Download.
