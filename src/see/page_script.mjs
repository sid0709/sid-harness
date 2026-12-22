// The page script as the harness gives it to every platform (`page::SCRIPT`): the function of `page.js`, with the
// script-event input of `page_input.js`, the frames of other sites of `page_frames.js`, the script page API of
// `page_eval.js`, the search for words of `page_find.js` and the events of `page_events.js` it calls. The tests read it from here.
import {readFileSync} from 'node:fs';

const read = name => readFileSync(new URL(`./${name}`, import.meta.url), 'utf8');

const parts = ['page_input.js', 'page_frames.js', 'page_eval.js', 'page_find.js', 'page_events.js'];

export const script = `((input, frames, evalPage, findWords, events) => ${read('page.js')})(${parts.map(read).join(', ')})`;
