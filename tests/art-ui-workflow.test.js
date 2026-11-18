'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { stripTypeScriptTypes } = require('node:module');
const { test } = require('node:test');

const source = fs.readFileSync(path.join(__dirname, '../frontend/src/api/workflow-query.ts'), 'utf8');
const helper = import('data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(source)).toString('base64'));

test('Art acceptance queries whole submitted orders with a real progress filter', async () => {
  const { workflowListPath } = await helper;
  const url = new URL(workflowListPath('acceptance', { q: '试剂 & 标准', status: 'partial', page: '2', pageSize: '20' }), 'http://labos.invalid');
  assert.equal(url.pathname, '/api/materials/requests');
  assert.equal(url.searchParams.get('status'), 'submitted');
  assert.equal(url.searchParams.get('acceptanceStatus'), 'partial');
  assert.equal(url.searchParams.get('q'), '试剂 & 标准');
  assert.equal(url.searchParams.get('page'), '2');
  assert.equal(url.searchParams.get('pageSize'), '20');
  assert.equal(new URL(workflowListPath('acceptance', {}), 'http://labos.invalid').searchParams.get('acceptanceStatus'), 'open');
});

test('Art workflow filters preserve supported pagination and reject invalid parameters', async () => {
  const { workflowQuery, workflowListPath } = await helper;
  assert.deepEqual(workflowQuery('issues', { q: ' water ', status: 'pending', from: 'invalid', redirect: 'https://invalid', page: '-1', pageSize: '500' }),
    { q: 'water', status: 'pending', page: '1', pageSize: '10' });
  assert.throws(() => workflowQuery('requests', { status: 'issued' }), /筛选状态/);
  assert.throws(() => workflowQuery('requests', { from: '2026-11-02&status=draft' }), /日期/);
  assert.throws(() => workflowListPath('https://invalid', {}), /业务类型/);
  assert.equal(new URL(workflowListPath('requests', { from: '2026-11-02', to: '2026-11-03' }), 'http://labos.invalid').searchParams.get('from'), '2026-11-02');
});

test('Art workflow details accept only positive safe integer identities', async () => {
  const { workflowDetailPath } = await helper;
  assert.equal(workflowDetailPath('acceptance', '12'), '/api/materials/requests/12');
  assert.equal(workflowDetailPath('issues', '4'), '/api/materials/issues/4');
  for (const id of ['0', '-1', '../auth/me', '9007199254740992', [], null]) {
    assert.throws(() => workflowDetailPath('requests', id), /业务编号/);
  }
});
