// The page script as the harness gives it to every platform (`page::SCRIPT`): the function of `page.js`, with the
// script-event input of `page_input.js` and the frames of other sites of `page_frames.js` it calls. The tests read it
// from here.
import {readFileSync} from 'node:fs';

const read = name => readFileSync(new URL(`./${name}`, import.meta.url), 'utf8');

export const script = `((input, frames) => ${read('page.js')})(${read('page_input.js')}, ${read('page_frames.js')})`;
