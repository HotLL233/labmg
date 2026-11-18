'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { stripTypeScriptTypes } = require('node:module');
const { test } = require('node:test');

const source = fs.readFileSync(path.join(__dirname, '../frontend/src/api/labos-client.ts'), 'utf8');
const client = import('data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(source)).toString('base64'));
const response = (data, status = 200) => new Response(JSON.stringify(data), {
  status, headers: { 'Content-Type': 'application/json' }
});

test('Art adapter preserves raw LabOS responses, credentials and request bodies', async t => {
  const { request } = await client;
  const calls = [];
  t.mock.method(globalThis, 'fetch', async (url, options) => {
    calls.push({ url, options });
    return response({ user: { id: 1 } }, 201);
  });
  const body = JSON.stringify({ username: 'synthetic', password: ' spaced synthetic password ' });
  assert.deepEqual(await request('/api/auth/login', {
    method: 'POST', body, credentials: 'omit', headers: new Headers({ 'X-Synthetic': 'yes' })
  }), { user: { id: 1 } });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].options.credentials, 'same-origin');
  assert.equal(calls[0].options.body, body);
  assert.equal(calls[0].options.headers.get('X-Synthetic'), 'yes');
  assert.equal(calls[0].options.headers.get('Content-Type'), 'application/json');
});

test('Art adapter rejects external paths before sending credentials', async t => {
  const { request } = await client;
  const fetch = t.mock.method(globalThis, 'fetch', async () => { throw Error('unexpected'); });
  for (const url of ['https://example.invalid/api/auth/login', '//example.invalid/api/', '/api\\login', '/api/\nlogin']) {
    await assert.rejects(request(url), /local LabOS API/);
  }
  assert.equal(fetch.mock.calls.length, 0);
});

test('Art adapter preserves unknown outcomes and row-level conflicts without retry', async t => {
  const { request, LabosError } = await client;
  const errors = [{ itemId: 2, field: 'quantity', message: 'synthetic conflict' }];
  const fetch = t.mock.method(globalThis, 'fetch', async () => response({
    error: 'synthetic result unknown', code: 'TRANSACTION_OUTCOME_UNKNOWN', uncertain: true, errors
  }, 503));
  await assert.rejects(request('/api/materials/requests/1/receipts/batch', { method: 'POST', body: '{}' }), error => {
    assert.ok(error instanceof LabosError);
    assert.equal(error.status, 503);
    assert.equal(error.code, 'TRANSACTION_OUTCOME_UNKNOWN');
    assert.equal(error.uncertain, true);
    assert.deepEqual(error.errors, errors);
    assert.equal(error.message, 'synthetic result unknown');
    return true;
  });
  assert.equal(fetch.mock.calls.length, 1);
});

test('Art adapter treats lost write responses as unknown but not failed reads', async t => {
  const { request } = await client;
  const fetch = t.mock.method(globalThis, 'fetch', async () => { throw Error('synthetic transport loss'); });
  await assert.rejects(request('/api/auth/setup', { method: 'POST', body: '{}' }), error => error.uncertain === true);
  await assert.rejects(request('/api/auth/me'), error => error.uncertain === false);
  assert.equal(fetch.mock.calls.length, 2);
});

test('Art adapter treats an unreadable write response as unknown', async t => {
  const { request } = await client;
  t.mock.method(globalThis, 'fetch', async () => new Response('<html>synthetic gateway</html>'));
  await assert.rejects(request('/api/auth/logout', { method: 'POST' }), error => error.uncertain === true);
});

test('Art identity validation does not accept demo or malformed permission data', async () => {
  const { checkedUser } = await client;
  assert.equal(checkedUser(null), null);
  const user = { id: 1, display_name: 'Synthetic user', role: 'MATERIAL', permissions: ['materials.read'] };
  assert.equal(checkedUser(user), user);
  for (const invalid of [undefined, {}, { ...user, id: 0 }, { ...user, permissions: ['read', null] }]) {
    assert.throws(() => checkedUser(invalid), /账号信息/);
  }
});

test('Art compatibility keeps original document and revision without accepting arbitrary hashes', async () => {
  const { legacyOriginalUrl } = await client;
  assert.equal(legacyOriginalUrl('#material-original=12&revision=3', '/', 'https://labos.invalid'),
    'https://labos.invalid/#material-original=12&revision=3');
  for (const hash of ['#/materials/inventory', '#material-original=0&revision=1',
    '#material-original=1&revision=1&redirect=https://invalid', '#material-original=9007199254740992&revision=1']) {
    assert.equal(legacyOriginalUrl(hash, '/', 'https://labos.invalid'), null);
  }
  assert.equal(legacyOriginalUrl('#material-original=1&revision=1', 'javascript:alert(1)', 'https://labos.invalid'), null);
});

test('native original links preserve exact revisions without leaving Art', async () => {
  const { nativeOriginalPath } = await client;
  assert.equal(nativeOriginalPath('#material-original=12&revision=3'), '/materials/original/12?revision=3');
  for (const hash of ['#material-original=0&revision=1', '#material-original=1&revision=0',
    '#material-original=1&revision=1&redirect=https://invalid', '#material-original=9007199254740992&revision=1']) {
    assert.equal(nativeOriginalPath(hash), null);
  }
});

test('server write failures remain uncertain even without an explicit outcome field', async t => {
  const { request } = await client;
  t.mock.method(globalThis, 'fetch', async () => response({ error: 'synthetic server failure' }, 500));
  await assert.rejects(request('/api/records', { method: 'POST', body: '{}' }), e => e.uncertain === true);
  await assert.rejects(request('/api/records'), e => e.uncertain === false);
});

test('Art quantity formatting retains milliunits and integer boundaries', async () => {
  const { formatScaled } = await client;
  assert.equal(formatScaled(0), '0');
  assert.equal(formatScaled(1001), '1.001');
  assert.equal(formatScaled(-1001), '-1.001');
  assert.equal(formatScaled(12345, 100), '123.45');
  assert.equal(formatScaled(Number.MAX_SAFE_INTEGER), '9007199254740.991');
  assert.equal(formatScaled(undefined), '—');
  assert.equal(formatScaled(1.5), '—');
});
