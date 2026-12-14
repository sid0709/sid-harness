import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

const script = readFileSync(new URL('./site_call.js', import.meta.url), 'utf8');

test('a request goes only to the site of the page, with its session, and answers with its status and text', async () => {
    const seen = [];
    const call = runInNewContext(`(${script})`, {
        location: {origin: 'https://app.example', href: 'https://app.example/p/1'},
        URL, AbortController, setTimeout, clearTimeout,
        fetch: async (url, init) => {
            seen.push([url, init]);
            return {status: 200, ok: true, headers: {get: () => 'application/json'}, text: async () => '{"rows":[1]}'};
        },
    });
    const answered = await call({url: '/api/query', method: 'POST', body: '{"q":1}', headers: {'x-client': '1'}, timeoutMs: 1000, limit: 100});
    assert.equal(answered.status, 200);
    assert.equal(answered.text, '{"rows":[1]}');
    assert.equal(seen[0][0], 'https://app.example/api/query');
    assert.equal(seen[0][1].credentials, 'same-origin');
    assert.equal(seen[0][1].body, '{"q":1}');
    assert.equal(seen[0][1].headers['x-client'], '1');
    // Another site is refused, whatever the address names, and nothing is sent.
    const other = await call({url: 'https://elsewhere.example/data', method: 'GET', timeoutMs: 1000, limit: 100});
    assert.equal(other.otherSite, 'https://app.example');
    assert.equal(seen.length, 1);
    // A read sends no body.
    await call({url: '/api/page', method: 'GET', body: 'x', timeoutMs: 1000, limit: 100});
    assert.equal(seen[1][1].body, undefined);
});
