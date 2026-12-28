import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';

const script = await readFile(new URL('./editor.js', import.meta.url), 'utf8');
function fixture({box={value:"A1"},grid=true,frame=false,ready="complete",activeId,refusals=0}={}) {
    const events = [];
    // A box in which Sheets says that it took no paste, after each of the first `refusals`.
    const alert = {shown:false, innerText:"There was a problem These cells are currently being loaded.", getClientRects:()=>alert.shown ? [{}] : [],
        querySelectorAll:()=>[{innerText:"OK",dispatchEvent(e) {if (e.type==='click') alert.shown=false;}}]};
    const cell = {isConnected:true, focus() {}, dispatchEvent(e) {events.push(e); alert.shown = events.length <= refusals;}};
    const location = new URL("https://docs.google.com/spreadsheets/d/test-id/edit#gid=17");
    let time = 0;
    const editor = vm.runInNewContext('(' + script + ')', {
        location, URLSearchParams,
        performance:{now:()=>time}, setTimeout(resolve,ms) {time += ms; resolve();},
        DataTransfer:class { setData(kind, data) {this[kind] = data;} },
        ClipboardEvent:class { constructor(type, fields) {Object.assign(this,fields,{type});} },
        MouseEvent:class { constructor(type) {this.type=type;} },
        document:{
            readyState:ready,
            querySelector:selector=>selector.includes('sheet-tab') ? {id:activeId} :
                selector.includes('#t-name-box') ? box : (grid ? cell : null),
            querySelectorAll:selector=>selector.includes('jfk-alert') ? [alert] : frame ? [{contentDocument:{querySelector:()=>cell}}] : [],
            createElement:()=>({insertRow:()=>({insertCell:()=>({style:{},setAttribute(){}})}),outerHTML:'<table/>'})
        }
    });
    return {events,editor,location};
}

test('a table is pasted once in the exact sheet, preserving long Unicode and quoted fields', async () => {
    const {events,editor,location} = fixture();
    assert.equal((await editor({create:true})).url, location.href);
    const value = 'か🙂'.repeat(40000);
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

test("a mounted editor in the event frame works before all resources finish loading", async () => {
    const {editor,events}=fixture({box:{textContent:" $A$1 "},grid:false,frame:true,ready:"interactive"});
    const result=await editor({id:"test-id",gid:"17",first:"A1",rows:[["内容"]]});
    assert.equal(result.diagnostics.target,"iframe");
    assert.equal(result.diagnostics.complete,false);
    assert.equal(result.diagnostics.reason,"dispatched");
    assert.equal(events.length,1);
});

test("missing name, wrong selection and editor timeouts report separate reasons without contents", async () => {
    for (const [opts,reason] of [[{box:null},"name_box_missing"],[{box:{value:"private"}},"selection_mismatch"],[{grid:false},"editor_missing"]]) {
        const {editor,events}=fixture(opts);
        const result=await editor({id:"test-id",gid:"17",first:"A1",rows:[["secret"]]});
        assert.equal(result.diagnostics.reason,reason);
        assert.equal(events.length,0);
        assert.doesNotMatch(JSON.stringify(result.diagnostics),/private|secret/);
    }
});

test("lost acknowledgement keeps the staged data and prevents a duplicate create",async()=>{
    const prelude=await readFile(new URL("./stage.js",import.meta.url),"utf8");
    let calls=0;
    const page="https://docs.google.com/spreadsheets/u/1/d/some-test-id/edit#gid=17&range=A1";
    const sandbox={sid:{},googleSheets:{
        create(){calls++;throw new Error(page+" save unverified");},
        writeRange(url){return {url,verified:true};}
    }};
    vm.runInNewContext(prelude,sandbox);
    const table=[["a","b"]];
    assert.throws(()=>sandbox.googleSheets.create("title",table,1),/unverified/);
    table[0][0]="changed";
    assert.equal(sandbox.sid.finalTable[0][0],"a");
    assert.equal(sandbox.sid.lastSheet,page);
    assert.throws(()=>sandbox.googleSheets.create("title",sandbox.sid.finalTable,1),/existing file/);
    assert.equal(calls,1);
    sandbox.googleSheets.writeRange(page,"A1",sandbox.sid.finalTable);
    assert.equal(sandbox.sid.pendingSheet,null);
});

test("a matching URL cannot override a different active worksheet",async()=>{
    const {editor,events}=fixture({activeId:"sheet-button-23"});
    const result=await editor({id:"test-id",gid:"17",first:"A1",rows:[["value"]]});
    assert.equal(result.diagnostics.activeTabKnown,true);
    assert.equal(result.diagnostics.reason,"gid_mismatch");
    assert.equal(result.diagnostics.frames,0);
    assert.ok(result.diagnostics.maxFrameGapMs>=16000);
    assert.equal(events.length,0);
});

test('a paste that Sheets refuses while the cells load is made again, and one it goes on refusing is said to be none', async () => {
    const table = {id:'test-id',gid:'17',first:'A1',rows:[['Day'],['x']]};
    const late = fixture({refusals:2});
    const result = await late.editor(table);
    assert.equal(result.sent,true);
    assert.equal(late.events.length,3);
    assert.equal(result.diagnostics.refusals,2);
    const never = fixture({refusals:1000});
    const refused = await never.editor(table);
    assert.match(refused.failed,/being loaded.*No paste sent/);
    assert.equal(refused.diagnostics.reason,'refused');
});
