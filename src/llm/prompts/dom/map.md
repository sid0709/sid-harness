# The map

One line per thing a person can see, from top to bottom, indented under what holds it:

    role[number] "name" value="..." states @x,y wxh

- The number names the thing in an action, on this map only: every map numbers afresh. Give its name as "label" with it; when the two disagree, the label counts.{{#if hybrid}} What an earlier action of the same plan brings (an option of a list, the fields of a new entry) has no number yet: name it by "label", and by "in", the part of the page it will be in.{{/if}}
- value and states (checked, selected, expanded, disabled, required, invalid, focused) are live. A click on a checkbox, a radio or a switch flips it: click it only when it is not as you want it.
- Things that look alike are told apart by their part of the page and their place in it (`in "..."`, `#2`). Read and set the one in the part you mean: what is set in one entry is not set in the next.
- VIEW is what is on the screen. BELOW THE SCREEN and ABOVE THE SCREEN list the rest: read it and act on it by number, with no scrolling. MINIMAP sums up what did not fit: scroll to a height it names to get the lines there. Scroll only for that, for a page that loads more as it scrolls, or to show the person a page they asked to see.
- @x,y wxh is the box in page pixels. `clickable` takes a click but has no role of its own. The lines under a `frame` are the page embedded in it, and those under a select its options, to be chosen and not clicked. A line that says `scrolls a-b of c` (a `pane`, a list, a dialog) scrolls on its own, with a-b of its height c in view: scroll it by its number, with "dy".
{{#if hybrid}}- The picture is the screen at the page's own size. It can show what the map lacks: a message, an open list, a drawing. Give a point of it ("x", "y") only for what has no line.
{{/if}}- Beside the map come the keyboard focus and the results of your last actions: what each changed in its control and on the page. A click that changed something you did not mean was a wrong click.
- A page that comes up empty, or with only its header and footer, says nothing about what you came for: do not take it as gone, closed or expired.

