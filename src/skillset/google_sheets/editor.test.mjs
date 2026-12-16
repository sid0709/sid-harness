import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';

const script = await readFile(new URL('./editor.js', import.meta.url), 'utf8');
function fixture() {
    const events = [];
    const cell = {isConnected:true, focus() {}, dispatchEvent(e) {events.push(e);}};
    const location = new URL("https://docs.google.com/spreadsheets/d/test-id/edit#gid=17");
    let time = 0;
    const editor = vm.runInNewContext('(' + script + ')', {
        location, URLSearchParams,
        performance:{now:()=>time}, setTimeout(resolve,ms) {time += ms; resolve();},
        DataTransfer:class { setData(kind, data) {this[kind] = data;} },
        ClipboardEvent:class { constructor(type, fields) {Object.assign(this,fields,{type});} },
        document:{
            readyState:'complete',
            querySelector:selector=>selector.includes('#t-name-box') ? {value:'A1'} : cell,
            createElement:()=>({insertRow:()=>({insertCell:()=>({style:{},setAttribute(){}})}),outerHTML:'<table/>'})
        }
    });
    return {events,editor,location};
}

test('a table is pasted once in the exact sheet, preserving long Unicode and quoted fields', async () => {
    const {events,editor,location} = fixture();
    assert.equal((await editor({create:true})).url, location.href);
    const value = '가🙂'.repeat(40000);
    const result = await editor({id:'test-id',gid:'17',first:'A1',rows:[['Company','About'],[value,'a\nb"c']]});
    assert.equal(result.sent,true);
    assert.equal(events.length,1);
    assert.equal(events[0].type,'paste');
    assert.equal(events[0].clipboardData['text/plain'],'Company\tAbout\n'+value+'\t"a\nb""c"');
});

test('an unexpected sheet, selection or sign-in page gets no paste', async () => {
    const {events,editor,location} = fixture();
    const target = {id:'test-id',gid:'17',first:'A1',rows:[['x']]};
    for (const wrong of [{id:'elsewhere'}, {gid:'0'}, {first:'B2'}]) {
        assert.ok((await editor({...target,...wrong})).failed);
    }
    location.hostname = 'accounts.google.com';
    assert.ok((await editor(target)).signedOut);
    assert.deepEqual(events,[]);
});
