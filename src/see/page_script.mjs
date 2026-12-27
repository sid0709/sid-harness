// The page script as the harness gives it to every platform (`page::SCRIPT`): the function of `page.js`, with the
// script-event input of `page_input.js`, the frames of other sites of `page_frames.js`, the script page API of
// `page_eval.js`, the search for words of `page_find.js`, the events of `page_events.js`, the filling in of a form of
// `page_fill.js`, the choosing in a list of `page_choose.js`, the page's rest of `page_rest.js`, where a control is pressed of
// `page_press.js`, what no model reads of a page of `page_private.js` and the forms of a page of `page_forms.js` it calls. The tests
// read it from here.
import {readFileSync} from 'node:fs';

const read = name => readFileSync(new URL(`./${name}`, import.meta.url), 'utf8');

const parts = ['page_input.js', 'page_frames.js', 'page_eval.js', 'page_find.js', 'page_events.js', 'page_fill.js', 'page_choose.js', 'page_rest.js', 'page_press.js', 'page_private.js', 'page_forms.js'];

export const script = `((input, frames, evalPage, findWords, events, fillIn, chooseIn, resting, press, privacy, formsOf) => ${read('page.js')})(${parts.map(read).join(', ')})`;
